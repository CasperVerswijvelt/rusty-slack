//! Group messages nobody has written in for months, for the sidebar's "Active only": one plain,
//! one with a draft and one whose last activity is unknown in the main demo, and a starred one
//! in the second workspace (another starred row would push the main demo's DMs out of sight).

use super::{Data, conv, messages, place};
use chrono::TimeZone;
use slack_store::ConversationKind;

/// Where the demo's messages end, and with it its clock for "Active only".
pub(crate) fn end() -> i64 {
    chrono::Utc
        .with_ymd_and_hms(2026, 12, 14, 16, 30, 0)
        .unwrap()
        .timestamp()
}

/// (id, the other members, days quiet); no days: never written in.
type Quiet = (&'static str, [&'static str; 2], Option<i64>);

pub(super) const MAIN_QUIET: &[Quiet] = &[
    ("GDEMOIDLE", ["UDEMO2", "UDEMO5"], Some(90)),
    ("GDEMODRAFT", ["UDEMO2", "UDEMO4"], Some(75)),
    ("GDEMONEW", ["UDEMO1", "UDEMO2"], None),
];

pub(super) const SECOND_QUIET: &[Quiet] = &[("GNWLKEPT", ["UNWL1", "UNWL2"], Some(120))];

/// Adds `quiet` to the demo, all read.
pub(super) fn extend(data: &mut Data, quiet: &[Quiet]) {
    let me = data.profile.self_id();
    for (i, &(id, members, days)) in quiet.iter().enumerate() {
        let mut c = conv(id, "", ConversationKind::Mpim);
        c.mpim_members = members.iter().map(|m| (*m).into()).collect();
        if let Some(days) = days {
            let authors = [members[0], members[1], me];
            let seed = 60 + i as u64;
            let top = messages(
                data.profile.texts,
                id,
                5,
                &authors,
                seed,
                end() - days * 86_400,
            );
            place(&mut c, &top, &[], 0, me);
            data.messages.extend(top);
        }
        data.convs.push(c);
    }
}
