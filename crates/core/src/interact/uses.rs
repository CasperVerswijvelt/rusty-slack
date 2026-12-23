//! What is remembered of the controls used in messages: the choices made, the use on its way
//! and the client tokens sent. In memory only.

use super::control::{Control, control};
use super::options::Menu;
use super::{
    Choice, ControlId, Held, HeldChoices, Place, Stamp, app_attachments, app_ref, message_controls,
};
use crate::mrkdwn::NameLookup;
use chrono_tz::Tz;
use slack_api::ClientToken;
use slack_store::{ElementRecord, MessageRecord};
use std::collections::HashMap;
use tokio::time::{Duration, Instant};

/// How long a sent client token opens a dialog.
const TOKEN_FOR: Duration = Duration::from_secs(10);

/// One workspace's uses.
#[derive(Debug, Default)]
pub struct Uses {
    /// The source takes them ([`crate::SlackSource::app_actions`]).
    pub(crate) on: bool,
    /// By conversation and ts.
    messages: HashMap<(String, String), MessageUse>,
    seq: u64,
    /// The client tokens sent within [`TOKEN_FOR`].
    pub(crate) tokens: Vec<(ClientToken, Instant)>,
    last_token: i64,
    /// The menu opened last.
    pub(crate) menu: Option<Menu>,
    /// The searches in menus so far.
    pub(crate) searches: u64,
}

#[derive(Debug)]
struct MessageUse {
    /// The message as `held` was chosen on it, with the edits since.
    rec: MessageRecord,
    held: HeldChoices,
    pending: Option<Pending>,
}

/// A use from its press until its controls are free again.
#[derive(Debug)]
struct Pending {
    seq: u64,
    /// Slack has not answered yet.
    sending: bool,
    /// The message changed since the press.
    edited: bool,
    /// The control's earlier state, for a failure. `None` once the controls changed.
    before: Option<(ControlId, Option<Held>)>,
}

/// Whether the controls and what is around them are the same: choices then stay.
fn same_blocks(a: &MessageRecord, b: &MessageRecord) -> bool {
    a.blocks == b.blocks
        && app_attachments(a)
            .map(|(id, a)| (id, &a.blocks))
            .eq(app_attachments(b).map(|(id, a)| (id, &a.blocks)))
}

fn same_content(a: &MessageRecord, b: &MessageRecord) -> bool {
    a.text == b.text && a.blocks == b.blocks && a.attachments == b.attachments
}

impl MessageUse {
    /// The message is now `rec`. Whether that changed it.
    fn changed(&mut self, rec: &MessageRecord) -> bool {
        if same_content(&self.rec, rec) {
            return false;
        }
        if !same_blocks(&self.rec, rec) {
            self.held.clear();
            if let Some(p) = &mut self.pending {
                p.before = None;
            }
        }
        self.rec = rec.clone();
        match &mut self.pending {
            // Only the answer ends a call.
            Some(p) if p.sending => p.edited = true,
            _ => self.pending = None,
        }
        true
    }
}

fn key(channel: &str, ts: &str) -> (String, String) {
    (channel.to_string(), ts.to_string())
}

impl Uses {
    fn get(&self, m: &MessageRecord) -> Option<&MessageUse> {
        if self.messages.is_empty() {
            return None;
        }
        self.messages.get(&key(&m.channel, &m.ts))
    }

    /// The controls of this message wait.
    pub(crate) fn busy(&self, m: &MessageRecord) -> bool {
        self.get(m).is_some_and(|u| u.pending.is_some())
    }

    /// The choices made in `m`; none when its blocks are others than those chosen on.
    pub(crate) fn held(&self, m: &MessageRecord) -> Option<&HeldChoices> {
        self.get(m)
            .filter(|u| same_blocks(&u.rec, m))
            .map(|u| &u.held)
    }

    /// A use of `id` in `m` starts, `held` with its new choice. Returns its number.
    pub(crate) fn begin(&mut self, m: &MessageRecord, id: &ControlId, held: HeldChoices) -> u64 {
        self.seq += 1;
        let before = self.held(m).and_then(|h| h.get(id)).cloned();
        let entry = MessageUse {
            rec: m.clone(),
            held,
            pending: Some(Pending {
                seq: self.seq,
                sending: true,
                edited: false,
                before: Some((id.clone(), before)),
            }),
        };
        self.messages.insert(key(&m.channel, &m.ts), entry);
        self.seq
    }

    /// The answer to use `seq` came. `wait`: the app's edit is to follow; the controls then stay
    /// busy, unless it came already. Returns whether they do.
    pub(crate) fn answered(
        &mut self,
        channel: &str,
        ts: &str,
        seq: u64,
        ok: bool,
        wait: bool,
    ) -> bool {
        let Some(u) = self.messages.get_mut(&key(channel, ts)) else {
            return false;
        };
        let Some(mut p) = u.pending.take_if(|p| p.seq == seq) else {
            return false;
        };
        if !ok && let Some((id, before)) = p.before.take() {
            match before {
                Some(held) => u.held.insert(id, held),
                None => u.held.remove(&id),
            };
        }
        if ok && wait && !p.edited {
            p.sending = false;
            u.pending = Some(p);
            return true;
        }
        self.forget_idle();
        false
    }

    /// The wait after use `seq` is over. Whether it still was on.
    pub(crate) fn free(&mut self, channel: &str, ts: &str, seq: u64) -> bool {
        let freed = self
            .messages
            .get_mut(&key(channel, ts))
            .is_some_and(|u| u.pending.take_if(|p| p.seq == seq).is_some());
        self.forget_idle();
        freed
    }

    /// An edit of a message, also one that is not loaded.
    pub(crate) fn update(&mut self, channel: &str, ts: &str, f: impl FnOnce(&mut MessageRecord)) {
        if let Some(u) = self.messages.get_mut(&key(channel, ts)) {
            let mut rec = u.rec.clone();
            f(&mut rec);
            u.changed(&rec);
            self.forget_idle();
        }
    }

    /// The message is gone.
    pub(crate) fn remove(&mut self, channel: &str, ts: &str) {
        self.messages.remove(&key(channel, ts));
    }

    /// Compares each used message with its loaded copies, as `copies` gives them: a refetch may
    /// have changed it. Returns the messages whose state changed.
    pub(crate) fn settle<'a>(
        &mut self,
        copies: impl Fn(&str, &str) -> Vec<&'a MessageRecord>,
    ) -> Vec<(String, String)> {
        let mut changed = Vec::new();
        for ((channel, ts), u) in &mut self.messages {
            // The channel's copy and the thread's may be of different age: one that fits counts.
            let loaded = copies(channel, ts);
            if loaded.iter().any(|m| same_content(&u.rec, m)) {
                continue;
            }
            if let Some(m) = loaded.first()
                && u.changed(m)
            {
                changed.push((channel.clone(), ts.clone()));
            }
        }
        self.forget_idle();
        changed
    }

    fn forget_idle(&mut self) {
        self.messages
            .retain(|_, u| u.pending.is_some() || !u.held.is_empty());
    }

    /// A new client token, noted as sent now.
    pub(crate) fn token(&mut self) -> ClientToken {
        let now = Instant::now();
        self.tokens
            .retain(|(_, at)| now.duration_since(*at) < TOKEN_FOR);
        // Never the same twice, also within one millisecond.
        self.last_token = chrono::Utc::now()
            .timestamp_millis()
            .max(self.last_token + 1);
        let token = ClientToken(format!("web-{}", self.last_token));
        self.tokens.push((token.clone(), now));
        token
    }
}

/// Draws the controls of one message.
pub(crate) struct Controls<'a> {
    /// The message, where its controls can be used.
    live: Option<&'a MessageRecord>,
    held: Option<&'a HeldChoices>,
    busy: bool,
    tz: Tz,
}

impl<'a> Controls<'a> {
    /// `uses`: `None` where controls are only shown.
    pub(crate) fn new(m: &'a MessageRecord, uses: Option<&'a Uses>, tz: Tz) -> Self {
        let uses = uses.filter(|u| u.on);
        Self {
            live: uses.map(|_| m),
            held: uses.and_then(|u| u.held(m)),
            busy: uses.is_some_and(|u| u.busy(m)),
            tz,
        }
    }

    /// For blocks that are not a message's.
    pub(crate) fn shown(tz: Tz) -> Self {
        Self {
            live: None,
            held: None,
            busy: false,
            tz,
        }
    }

    /// Element `e` at `index` of a block of the message, or of its attachment `attachment`.
    pub(crate) fn control(
        &self,
        attachment: Option<i64>,
        index: usize,
        e: &ElementRecord,
        names: &impl NameLookup,
    ) -> Control {
        let id = self
            .live
            // Without a bot there is nobody to tell.
            .filter(|m| app_ref(m, attachment, "").is_some())
            .and_then(|m| {
                let place = Place::Message {
                    conversation: m.channel.clone(),
                    ts: m.ts.clone(),
                };
                ControlId::new(place, attachment, e, index)
            })
            // A legacy action without it cannot be sent.
            .filter(|_| {
                let legacy = e.info().and_then(|i| i.legacy.as_ref());
                legacy.is_none_or(|l| l.callback_id.is_some())
            });
        let held = id.as_ref().and_then(|id| self.held?.get(id));
        control(id, e, held, self.busy, names, self.tz)
    }
}

/// The control `id` of `m`, when it still is the one `stamp` was drawn from.
pub(crate) fn drawn<'a>(
    m: &'a MessageRecord,
    id: &ControlId,
    stamp: Stamp,
) -> Option<&'a ElementRecord> {
    message_controls(m)
        .into_iter()
        .find(|(i, e)| i == id && Stamp::of(e) == Some(stamp))
        .map(|(_, e)| e)
}

/// Whether two choices are the same one: no choice and a cleared one are, and the order of a
/// list does not count.
pub(crate) fn same_choice(a: Option<&Choice>, b: Option<&Choice>) -> bool {
    fn sorted<T: Ord + Clone>(list: &[T]) -> Vec<T> {
        let mut list = list.to_vec();
        list.sort();
        list
    }
    let plain = |c: Option<&Choice>| {
        let c = match c? {
            Choice::Options(l) => Choice::Options(sorted(l)),
            Choice::Users(l) => Choice::Users(sorted(l)),
            Choice::Conversations(l) => Choice::Conversations(sorted(l)),
            Choice::Channels(l) => Choice::Channels(sorted(l)),
            c => c.clone(),
        };
        let none = match &c {
            Choice::Options(l) => l.is_empty(),
            Choice::Users(l) | Choice::Conversations(l) | Choice::Channels(l) => l.is_empty(),
            Choice::Cleared => true,
            _ => false,
        };
        (!none).then_some(c)
    };
    plain(a) == plain(b)
}
