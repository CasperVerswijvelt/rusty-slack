//! `OpenLinked`: a clicked channel mention or message link.

use crate::sync_support::*;
use slack_core::*;

fn open(core: &Core, channel: &str, ts: Option<&str>) {
    core.send(Command::OpenLinked {
        channel: channel.into(),
        ts: ts.map(Into::into),
        thread_ts: None,
    });
}

#[test]
fn a_channel_slack_does_not_show_says_so_and_stays_put() {
    let (core, rx) = start_demo();
    let before = core.view().selected.clone();
    open(&core, "CNOPE", None);
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't open this channel. It may be private or deleted."
    );
    assert_eq!(v.selected, before);
}

#[test]
fn a_channel_outside_the_sidebar_opens_under_its_name() {
    let mut f = fake(AuthResult::Ok);
    f.infos.insert(
        "C9".into(),
        slack_api::ConversationInfo {
            id: "C9".into(),
            name: "elsewhere".into(),
            ..blank_info()
        },
    );
    f.full
        .insert("C9".into(), vec![api_msg("1700000000.000100", "U1", "far")]);
    let (core, rx) = ready(f);
    open(&core, "C9", Some("1700000000.000100"));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C9") && !v.messages.is_empty()
    });
    assert_eq!(v.channel_title, "#elsewhere");
    assert_eq!(v.highlight, Some(("C9".into(), "1700000000.000100".into())));
}
