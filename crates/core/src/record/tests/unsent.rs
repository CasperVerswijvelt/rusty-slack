use super::*;

#[test]
fn unsent_of_lists_the_finished_recordings_of_one_team() {
    let mut records = Records::default();
    let target = |team: &str, composer: &str| RecordTarget {
        team: team.into(),
        composer: composer.into(),
    };
    let start = |r: &mut Records, team: &str, composer: &str, id: &str| {
        assert!(r.begin(&target(team, composer), RecordKind::Voice, id.into()));
        r.step(id, RecordEvent::Started);
        r.step(id, RecordEvent::Elapsed(12.7));
    };
    let finish = |r: &mut Records, id: &str| {
        r.step(id, RecordEvent::Stop);
        r.step(id, RecordEvent::Finished { duration: 12.7 });
    };
    start(&mut records, "T1", "C1", "a");
    finish(&mut records, "a");
    start(&mut records, "T2", "C1", "b");
    finish(&mut records, "b");
    start(&mut records, "T1", "C2", "c");
    records.step("c", RecordEvent::Stop);
    let recording = |key: &str, id: &str, seconds: u32, busy| UnsentRecording {
        key: key.into(),
        id: id.into(),
        seconds,
        label: format!("Voice clip, 0:{seconds:02}"),
        busy,
    };
    // One still being written is busy.
    assert_eq!(
        records.unsent_of("T1"),
        [
            recording("C1", "a", 12, false),
            recording("C2", "c", 12, true)
        ]
    );
    records.step("c", RecordEvent::Finished { duration: 3.0 });
    records.step("a", RecordEvent::Send);
    assert!(records.unsent_of("T1")[0].busy);
    // One being made now is not unsent yet.
    start(&mut records, "T1", "C3", "d");
    assert_eq!(records.unsent_of("T1").len(), 2);
}
