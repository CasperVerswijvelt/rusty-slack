//! The filters of the DMs and Activity lists: kept in this workspace's cache, never sent to
//! Slack.

use super::serve::Ctx;
use crate::model::Model;
use crate::source::SlackSource;
use crate::views::{ActivityKinds, SideChoice, SideChoices};
use slack_store::Store;
use std::sync::Arc;

const DMS_UNREADS_PREF: &str = "dms_unreads";
const ACTIVITY_UNREADS_PREF: &str = "activity_unreads";
const ACTIVITY_KINDS_PREF: &str = "activity_kinds";
const ACTIVITY_VIP_PREF: &str = "activity_vip_only";

/// The cached choices. A value that cannot be read is the default.
pub(super) fn load(store: &Store, m: &mut Model) {
    let pref = |name| store.pref(name).ok().flatten();
    let on = |name| pref(name).is_some_and(|v| v == "true");
    m.side_choices = SideChoices {
        dms_unreads: on(DMS_UNREADS_PREF),
        activity_unreads: on(ACTIVITY_UNREADS_PREF),
        kinds: pref(ACTIVITY_KINDS_PREF)
            .and_then(|v| ActivityKinds::from_pref(&v))
            .unwrap_or_default(),
        vip_only: on(ACTIVITY_VIP_PREF),
    };
}

/// [`super::Command::SetSideChoice`].
pub(super) fn set<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, choice: SideChoice) {
    let now = {
        let mut m = ctx.model.lock().unwrap();
        m.side_choices.set(choice);
        m.side_choices
    };
    let (name, value) = match choice {
        SideChoice::DmsUnreads(_) => (DMS_UNREADS_PREF, now.dms_unreads.to_string()),
        SideChoice::ActivityUnreads(_) => (ACTIVITY_UNREADS_PREF, now.activity_unreads.to_string()),
        SideChoice::ActivityKind { .. } => (ACTIVITY_KINDS_PREF, now.kinds.pref()),
        SideChoice::ActivityVipOnly(_) => (ACTIVITY_VIP_PREF, now.vip_only.to_string()),
    };
    // A cache that cannot be written only loses the choice across a restart.
    let _ = ctx.store.lock().unwrap().set_pref(name, &value);
    if !matches!(choice, SideChoice::DmsUnreads(_)) {
        super::activity::choice_changed(ctx);
    }
    ctx.publish();
}
