//! The mark a conversation or thread carries while its message box holds something unsent.

use super::{RecordPhase, Records};
use crate::ChannelRow;

/// What marks a row in the sidebar or the Threads list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Draft,
    Recording,
}

/// The mark of a row with `mentions`: a mention badge takes its place, and a recording wins
/// over a draft.
pub fn composer_marker(mentions: u32, draft: bool, recording: bool) -> Option<Marker> {
    match () {
        () if mentions > 0 => None,
        () if recording => Some(Marker::Recording),
        () => draft.then_some(Marker::Draft),
    }
}

impl Records {
    /// The message box `composer` of `team` holds a recording that was stopped and is not sent
    /// or deleted yet.
    pub fn unsent(&self, team: &str, composer: &str) -> bool {
        use RecordPhase as P;
        self.list.iter().any(|r| {
            let here = r.target.team == team && r.target.composer == composer;
            let stopped = matches!(
                r.phase,
                P::Finishing | P::Preview | P::Sending | P::Failed(_)
            );
            here && stopped
        })
    }
}

impl ChannelRow {
    /// [`ChannelRow::a11y_label`], saying also that it holds an unsent `recording`.
    pub fn spoken_label(&self, recording: bool) -> String {
        let mut label = self.a11y_label.clone();
        if recording {
            label.push_str(", unsent recording");
        }
        label
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{RecordEvent as E, RecordKind, RecordTarget};

    fn target(composer: &str) -> RecordTarget {
        RecordTarget {
            team: "T1".into(),
            composer: composer.into(),
        }
    }

    #[test]
    fn a_recording_wins_over_a_draft_and_a_badge_over_both() {
        assert_eq!(composer_marker(0, false, false), None);
        assert_eq!(composer_marker(0, true, false), Some(Marker::Draft));
        assert_eq!(composer_marker(0, false, true), Some(Marker::Recording));
        assert_eq!(composer_marker(0, true, true), Some(Marker::Recording));
        assert_eq!(composer_marker(2, true, true), None);
    }

    #[test]
    fn a_recording_is_unsent_from_its_stop_until_sent_or_deleted() {
        let mut r = Records::default();
        let unsent = |r: &Records| r.unsent("T1", "C1:1.2");
        assert!(r.begin(&target("C1:1.2"), RecordKind::Voice, "a".into()));
        assert!(!unsent(&r), "asking");
        r.step("a", E::Started);
        assert!(!unsent(&r), "recording");
        r.step("a", E::Stop);
        assert!(unsent(&r), "stopped, the file is being written");
        r.step("a", E::Finished { duration: 3.0 });
        assert!(unsent(&r), "preview");
        assert!(!r.unsent("T1", "C1"), "not the channel of the thread");
        assert!(!r.unsent("T2", "C1:1.2"), "not another workspace");
        r.step("a", E::Send);
        assert!(unsent(&r), "sending");
        r.step("a", E::SendFailed("no".into()));
        assert!(unsent(&r), "failed");
        r.step("a", E::Send);
        r.step("a", E::Sent);
        assert!(!unsent(&r), "sent");
        assert!(r.begin(&target("C1:1.2"), RecordKind::Voice, "b".into()));
        r.step("b", E::Started);
        r.step("b", E::Stop);
        r.step("b", E::Discard);
        assert!(!unsent(&r), "deleted");
    }

    #[test]
    fn the_label_says_draft_and_unsent_recording() {
        let mut row = ChannelRow {
            peer: None,
            id: "C1".into(),
            name: "general".into(),
            kind: crate::ChannelKind::Channel,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: true,
            last_activity: None,
            member_count: 0,
            muted: false,
            presence: None,
            out_of_sight: false,
            starred: false,
            status: None,
            a11y_label: String::new(),
            general: false,
            second_name: String::new(),
            search_name: String::new(),
            last_message: String::new(),
            aliases: Vec::new(),
            home: crate::SectionKind::Channels,
            vip: false,
            vip_can_change: false,
            lifted_from: None,
        };
        row.a11y_label = row.read_label();
        assert_eq!(row.spoken_label(false), "general, draft");
        assert_eq!(row.spoken_label(true), "general, draft, unsent recording");
    }
}
