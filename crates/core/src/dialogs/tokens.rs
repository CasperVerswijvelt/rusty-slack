//! The client tokens that may open a dialog here. Every client of the user hears of every
//! dialog: only one that answers a call of this client opens.

use slack_api::ClientToken;
use std::time::Duration;

/// How long after its call a dialog may open, whatever the event says.
const LIMIT: Duration = Duration::from_secs(10);

/// The tokens of one workspace. Times are unix milliseconds.
#[derive(Debug, Default)]
pub(crate) struct Tokens {
    last: i64,
    sent: Vec<(ClientToken, i64)>,
}

impl Tokens {
    /// A token no earlier call had.
    pub(crate) fn fresh(&mut self, now: i64) -> ClientToken {
        self.last = now.max(self.last + 1);
        ClientToken(format!("web-{}", self.last))
    }

    /// The call with `token` leaves now, and may open a dialog.
    pub(crate) fn record(&mut self, token: ClientToken, now: i64) {
        self.sent.retain(|(_, at)| age(*at, now) < LIMIT);
        self.sent.push((token, now));
    }

    /// Whether `token` may open a dialog now. It cannot open another one.
    pub(crate) fn take(
        &mut self,
        token: &ClientToken,
        timeout: Option<Duration>,
        now: i64,
    ) -> bool {
        let Some(i) = self.sent.iter().position(|(t, _)| t == token) else {
            return false;
        };
        let (_, at) = self.sent.swap_remove(i);
        age(at, now) < timeout.unwrap_or(LIMIT).min(LIMIT)
    }
}

/// Zero when the clock was set back in between.
fn age(at: i64, now: i64) -> Duration {
    Duration::from_millis(u64::try_from(now.saturating_sub(at)).unwrap_or(0))
}
