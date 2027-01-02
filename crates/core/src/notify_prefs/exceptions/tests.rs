use super::*;
use crate::TempMuteFor;
use crate::notify_prefs::ChannelPrefs;
use slack_store::ConversationRecord;

const NOW: i64 = 1_779_012_000;

fn conv(id: &str, name: &str, kind: ConversationKind) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: None,
        mpim_members: Vec::new(),
        last_read: None,
    }
}

fn level(m: &mut Model, id: &str, level: Level) {
    m.notify.channels.insert(
        id.into(),
        ChannelPrefs {
            desktop: Some(level),
            ..Default::default()
        },
    );
}

fn mute(m: &mut Model, id: &str) {
    m.muted.entry("test".into()).or_default().insert(id.into());
}

fn temp(m: &mut Model, id: &str, until: i64) {
    let c = m.notify.channels.entry(id.into()).or_default();
    c.temp_mute_until = Some(until);
}

fn model(ids: &[(&str, &str, ConversationKind)]) -> Model {
    Model {
        convs: ids.iter().map(|(i, n, k)| conv(i, n, *k)).collect(),
        ..Model::default()
    }
}

fn rows(m: &Model) -> Vec<ExceptionRow> {
    m.notify_exceptions(&m.names(), NOW, chrono_tz::UTC)
}

fn ids(m: &Model) -> Vec<String> {
    rows(m).into_iter().map(|r| r.id).collect()
}

use ConversationKind::{Channel, Im, Mpim};

#[test]
fn a_level_a_mute_or_a_temporary_mute_lists_and_nothing_else_does() {
    let mut m = model(&[
        ("C1", "level", Channel),
        ("C2", "muted", Channel),
        ("C3", "both", Channel),
        ("C4", "temp", Channel),
        ("C5", "expired", Channel),
        ("C6", "same", Channel),
        ("C7", "plain", Channel),
        ("C8", "own-nothing", Channel),
        ("G1", "mpdm-a--b-1", Mpim),
        ("G2", "mpdm-c--d-1", Mpim),
    ]);
    level(&mut m, "C1", Level::Everything);
    mute(&mut m, "C2");
    level(&mut m, "C3", Level::Everything);
    mute(&mut m, "C3");
    temp(&mut m, "C4", NOW + 60);
    temp(&mut m, "C5", NOW - 60);
    level(&mut m, "C6", Level::Mentions);
    level(&mut m, "C8", Level::Nothing);
    // A group's default is every message.
    level(&mut m, "G1", Level::Everything);
    level(&mut m, "G2", Level::Mentions);
    // Not known here.
    level(&mut m, "CGONE", Level::Everything);
    mute(&mut m, "CGONE2");
    let mut got = ids(&m);
    got.sort();
    assert_eq!(got, ["C1", "C2", "C3", "C4", "G2"]);
}

#[test]
fn channels_come_first_and_each_kind_is_sorted_by_name() {
    let mut m = model(&[
        ("D1", "bo", Im),
        ("C1", "Zoo", Channel),
        ("G1", "mpdm-a--b-1", Mpim),
        ("C2", "apple", Channel),
    ]);
    for id in ["D1", "C1", "G1", "C2"] {
        mute(&mut m, id);
    }
    assert_eq!(ids(&m), ["C2", "C1", "G1", "D1"]);
}

fn set(channel: &str, level: Level) -> Command {
    Command::SetChannelLevel {
        channel: channel.into(),
        level,
    }
}

fn unmute() -> Command {
    Command::SetMuted {
        channel: "C1".into(),
        muted: false,
    }
}

fn untemp() -> Command {
    Command::TempMute {
        channel: "C1".into(),
        mute: TempMuteFor::At(0),
    }
}

#[test]
fn reset_clears_the_mutes_and_writes_the_default_over_another_level() {
    let mut m = model(&[("C1", "one", Channel)]);
    level(&mut m, "C1", Level::Everything);
    mute(&mut m, "C1");
    temp(&mut m, "C1", NOW + 60);
    assert_eq!(
        rows(&m)[0].reset(),
        [unmute(), untemp(), set("C1", Level::Mentions)]
    );
    // Muted only: no level is written.
    let mut m = model(&[("C1", "one", Channel)]);
    mute(&mut m, "C1");
    assert_eq!(rows(&m)[0].reset(), [unmute()]);
    let mut m = model(&[("C1", "one", Channel)]);
    temp(&mut m, "C1", NOW + 60);
    assert_eq!(rows(&m)[0].reset(), [untemp()]);
}

#[test]
fn a_toggle_sends_what_the_bell_does_and_says_whether_the_row_goes() {
    use BellChoice::{AllNewPosts, JustMentions, MuteAndHide};
    let mut m = model(&[("C1", "one", Channel)]);
    level(&mut m, "C1", Level::Everything);
    let row = rows(&m).remove(0);
    assert_eq!(row.bell.choice(), AllNewPosts);
    assert!(row.choose(AllNewPosts).is_empty());
    assert_eq!(row.choose(JustMentions), [set("C1", Level::Mentions)]);
    assert!(row.leaves_on(JustMentions));
    assert!(!row.leaves_on(AllNewPosts) && !row.leaves_on(MuteAndHide));
    mute(&mut m, "C1");
    let row = rows(&m).remove(0);
    assert_eq!(row.bell.choice(), MuteAndHide);
    assert_eq!(
        row.choose(AllNewPosts),
        [set("C1", Level::Everything), unmute()]
    );
    assert!(!row.leaves_on(AllNewPosts));
    assert!(row.leaves_on(JustMentions));
}

#[test]
fn under_a_default_of_nothing_no_conversation_is_written_nothing() {
    for (id, kind) in [("C1", Channel), ("D1", Im), ("G1", Mpim)] {
        let mut m = model(&[(id, "one", kind)]);
        (m.notify.global, m.notify.mpdm) = (Level::Nothing, Level::Nothing);
        assert!(ids(&m).is_empty(), "{id}: follows the default");
        // An own `nothing` still notifies mentions, so it is listed and cannot be reset.
        for own in [Level::Nothing, Level::Mentions, Level::Everything] {
            level(&mut m, id, own);
            let row = rows(&m).remove(0);
            assert!(!row.can_reset(), "{id} {own:?}");
            assert!(row.reset().is_empty(), "{id} {own:?}");
            assert!(!row.leaves_on(BellChoice::JustMentions), "{id} {own:?}");
        }
        // Muted only: the unmute reaches the default.
        m.notify.channels.clear();
        mute(&mut m, id);
        let row = rows(&m).remove(0);
        assert!(row.can_reset(), "{id}");
        let channel = id.into();
        let muted = false;
        assert_eq!(row.reset(), [Command::SetMuted { channel, muted }]);
    }
}

#[test]
fn an_own_nothing_reads_as_mentions_beside_any_default() {
    let mut m = model(&[("C1", "one", Channel)]);
    level(&mut m, "C1", Level::Nothing);
    assert!(ids(&m).is_empty(), "the default is mentions");
    m.notify.global = Level::Everything;
    assert_eq!(rows(&m)[0].reset(), [set("C1", Level::Everything)]);
}
