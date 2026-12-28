//! Counting the emoji you use, for "Frequently used".

use super::serve::Ctx;
use super::take_back::now_ms;

/// The reaction `name` was added.
pub(super) fn reaction<S: Send + Sync + 'static>(ctx: &Ctx<S>, name: &str) {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    keep(ctx, &[crate::emoji_use::counted_name(name, &custom)]);
}

/// A message of yours with the mrkdwn `text`.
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
        let _ = ctx.store.lock().unwrap().replace_emoji_use(&m.emoji_use);
    }
    ctx.publish();
}
