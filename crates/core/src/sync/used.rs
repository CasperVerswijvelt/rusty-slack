//! What your own actions add up to: the emoji counted for "Frequently used", and the sound of a
//! message going out.

use super::serve::Ctx;
use super::take_back::now_ms;
use std::sync::atomic::Ordering;

/// The reaction `name` was added.
pub(super) fn reaction<S: Send + Sync + 'static>(ctx: &Ctx<S>, name: &str) {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    keep(ctx, &[crate::emoji_use::counted_name(name, &custom)]);
}

/// A message you wrote here is on its way, with the mrkdwn `text`: counted, and heard
/// ([`crate::Core::take_went_out`]). The caller publishes after. Not for a retry.
pub(super) fn sent<S: Send + Sync + 'static>(ctx: &Ctx<S>, text: &str) {
    went_out(ctx);
    message(ctx, text);
}

/// [`sent`] for a message with no text of its own.
pub(super) fn went_out<S>(ctx: &Ctx<S>) {
    // "Mute all sounds from Slack" holds for this one too.
    if !ctx.model.lock().unwrap().notify.mute_sounds {
        ctx.shared.went_out.store(true, Ordering::SeqCst);
    }
}

/// A message of yours with the mrkdwn `text`, counted without the sound.
pub(super) fn message<S: Send + Sync + 'static>(ctx: &Ctx<S>, text: &str) {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    keep(ctx, &crate::emoji_use::in_message(text, &custom));
}

fn keep<S: Send + Sync + 'static>(ctx: &Ctx<S>, names: &[String]) {
    if names.is_empty() {
        return;
    }
    {
        // Written under the model lock: an older count must not land over a newer one.
        let mut m = ctx.model.lock().unwrap();
        crate::emoji_use::count(&mut m.emoji_use, names, now_ms());
        m.rank_emoji();
        let _ = ctx.store.lock().unwrap().replace_emoji_use(&m.emoji_use);
    }
    ctx.publish();
}
