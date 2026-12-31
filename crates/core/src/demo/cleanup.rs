//! Channels for "Clean up your channel list", which the demo gets when the dialog first opens:
//! as joined channels from the start they would move every demo sidebar. In the demo's clock.

use super::{conv, end};
use crate::model::Change;
use crate::source::SlackSource;
use crate::sync::Ctx;
use slack_store::ConversationKind;

/// (id, name, private, muted, days since the newest message read, unread since).
type Stale = (&'static str, &'static str, bool, bool, Option<i64>, bool);

const STALE: [Stale; 5] = [
    ("CDEMOOLD1", "offsite-2025", false, false, Some(400), false),
    ("CDEMOOLD2", "project-kickoff", true, false, Some(277), true),
    ("CDEMOOLD3", "lunch-club", false, true, Some(190), true),
    ("CDEMOOLD4", "beta-feedback", false, false, Some(109), false),
    ("CDEMOOLD5", "sandbox", false, false, None, false),
];

/// Adds them once, and gives the demo's read channels the read mark Slack would. Does nothing
/// outside the demo.
pub(crate) fn seed<S: SlackSource>(ctx: &Ctx<S>) {
    let added = {
        let mut m = ctx.model.lock().unwrap();
        if m.clock_end.is_none() || m.cleanup.seeded {
            return;
        }
        m.cleanup.seeded = true;
        for c in &mut m.convs {
            if c.kind == ConversationKind::Channel && c.last_read.is_none() && !c.unread {
                c.last_read.clone_from(&c.latest_ts);
            }
        }
        let mut added = Vec::new();
        for (id, name, private, muted, days, unread) in STALE {
            let mut c = conv(id, name, ConversationKind::Channel);
            c.is_private = private;
            let ts = |secs: i64| format!("{secs}.000100");
            match days {
                Some(days) => {
                    let read = end() - days * 86_400;
                    c.last_read = Some(ts(read));
                    c.latest_ts = Some(ts(read + i64::from(unread) * 3600));
                }
                None => c.last_read = Some("0000000000.000000".into()),
            }
            c.unread = unread;
            if muted {
                let change = m.change(Change::Mute(id.into(), true));
                m.settle_change(change, true);
            }
            added.push(c);
        }
        m.convs.extend(added.clone());
        added
    };
    if let Err(e) = ctx.store.lock().unwrap().put_conversations(&added) {
        ctx.fail(e.into());
    }
}
