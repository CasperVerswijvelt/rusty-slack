use super::*;
use crate::{ConvView, ThreadView, ViewBody, ViewData, ViewKind, ViewState, ViewStatus};

mod systems;
mod unsent;
mod video;

fn target(composer: &str) -> RecordTarget {
    RecordTarget {
        team: "T1".into(),
        composer: composer.into(),
    }
}

/// Records with one voice recording "a" in composer C1, asking.
fn asking() -> Records {
    let mut r = Records::default();
    assert!(r.begin(&target("C1"), RecordKind::Voice, "a".into()));
    r
}

fn after(events: &[RecordEvent]) -> Records {
    let mut r = asking();
    for e in events {
        r.step("a", e.clone());
    }
    r
}

fn recording() -> Records {
    after(&[RecordEvent::Started, RecordEvent::Elapsed(3.0)])
}

fn preview() -> Records {
    after(&[
        RecordEvent::Started,
        RecordEvent::Stop,
        RecordEvent::Finished { duration: 3.0 },
    ])
}

fn phase(r: &Records) -> Option<RecordPhase> {
    r.view(&target("C1")).map(|v| v.phase)
}

const DENIED: Fault = Fault::Denied(RecordKind::Voice);
const START_FAILED: Fault = Fault::StartFailed(RecordKind::Voice);

#[test]
fn elapsed_at_the_cap_stops_and_keeps() {
    let mut r = recording();
    assert_eq!(r.step("a", RecordEvent::Elapsed(299.9)), []);
    let effects = r.step("a", RecordEvent::Elapsed(MAX_RECORD_SECONDS));
    assert!(effects.contains(&RecordEffect::StopCapture));
    assert!(!effects.contains(&RecordEffect::DeleteFiles));
    assert_eq!(phase(&r), Some(RecordPhase::Finishing));
    r.step("a", RecordEvent::Finished { duration: 300.0 });
    let view = r.view(&target("C1")).unwrap();
    assert_eq!(view.phase, RecordPhase::Preview);
    assert_eq!(view.time, "5:00");
    assert_eq!(view.note.as_deref(), Some("Reached the 5 minute limit"));
}

#[test]
fn files_are_deleted_only_by_the_deletion_rule() {
    use RecordEvent as E;
    let send = |mut r: Records| {
        r.step("a", E::Send);
        r
    };
    let failed = |mut r: Records| {
        r.step("a", E::Send);
        r.step("a", E::SendFailed("no".into()));
        r
    };
    let events = [
        E::Granted,
        E::Started,
        E::Level(0.5),
        E::Elapsed(1.0),
        E::Elapsed(400.0),
        E::Stop,
        E::Discard,
        E::Refused(DENIED),
        E::Refused(START_FAILED),
        E::Hidden,
        E::Interrupted { duration: 1.0 },
        E::Retry,
        E::Dismiss,
        E::Finished { duration: 1.0 },
        E::Finished { duration: 0.0 },
        E::Send,
        E::Sent,
        E::SendFailed("no".into()),
        E::SaveFailed,
        E::Lost,
        E::SignedOutByUser,
    ];
    type Build<'a> = &'a dyn Fn() -> Records;
    let finishing = || after(&[E::Started, E::Stop]);
    let sending = || send(preview());
    let failed = || failed(preview());
    let denied = || after(&[E::Refused(DENIED)]);
    let broke = || after(&[E::Refused(START_FAILED)]);
    // Phase, how to reach it, and the events that may delete there.
    let discard = [E::Discard, E::SignedOutByUser];
    let cancel = [
        E::Discard,
        E::Stop,
        E::Hidden,
        E::Refused(DENIED),
        E::Refused(START_FAILED),
        E::SignedOutByUser,
    ];
    let sent = [E::Sent, E::SignedOutByUser];
    let out = [E::SignedOutByUser];
    let table: [(&str, Build, &[E]); 8] = [
        ("asking", &asking, &cancel),
        ("recording", &recording, &discard),
        ("finishing", &finishing, &discard),
        ("preview", &preview, &discard),
        ("sending", &sending, &sent),
        ("failed", &failed, &discard),
        ("denied", &denied, &out),
        ("start failed", &broke, &out),
    ];
    for (name, build, may_delete) in table {
        for event in &events {
            let mut r = build();
            let effects = r.step("a", event.clone());
            let deletes = effects.contains(&RecordEffect::DeleteFiles);
            assert_eq!(deletes, may_delete.contains(event), "{name}: {event:?}");
            // Cancelling a capture deletes its file, so it only goes with a delete.
            if effects.contains(&RecordEffect::CancelCapture) {
                assert!(deletes, "{name}: {event:?} cancels and keeps");
            }
        }
    }
}

#[test]
fn a_stop_error_keeps_the_file_with_the_last_elapsed_time() {
    for event in [
        RecordEvent::Finished { duration: 0.0 },
        RecordEvent::Refused(START_FAILED),
    ] {
        let mut r = recording();
        r.step("a", RecordEvent::Stop);
        let effects = r.step("a", event);
        assert!(!effects.contains(&RecordEffect::DeleteFiles));
        assert_eq!(phase(&r), Some(RecordPhase::Preview));
        assert_eq!(r.saved("a").unwrap().0, 3.0);
    }
}

#[test]
fn a_failed_save_says_whether_the_file_is_kept() {
    for (event, said) in [
        (
            RecordEvent::SaveFailed,
            "Couldn't save the recording properly. It is kept.",
        ),
        (RecordEvent::Lost, "Couldn't save the recording."),
    ] {
        let mut r = preview();
        assert_eq!(
            r.step("a", event),
            [RecordEffect::Announce(said.to_string())]
        );
        let view = r.view(&target("C1")).unwrap();
        assert_eq!(view.phase, RecordPhase::Preview);
        assert_eq!(view.note.as_deref(), Some(said));
    }
}

#[test]
fn it_waits_for_permission_only_until_the_answer() {
    let label = |r: &Records| r.view(&target("C1")).unwrap().label;
    assert_eq!(label(&asking()), "Waiting for permission");
    let mut r = after(&[RecordEvent::Granted]);
    assert_eq!(label(&r), "Starting");
    assert!(r.is_asking("a"));
    r.step("a", RecordEvent::Refused(START_FAILED));
    r.step("a", RecordEvent::Retry);
    assert_eq!(label(&r), "Waiting for permission", "it asks again");
}

#[test]
fn hidden_while_asking_cancels() {
    let mut r = asking();
    let effects = r.step("a", RecordEvent::Hidden);
    assert_eq!(
        effects,
        [RecordEffect::CancelCapture, RecordEffect::DeleteFiles]
    );
    assert_eq!(phase(&r), None);
    assert!(r.active().is_none());
}

#[test]
fn hidden_while_recording_stops_and_keeps() {
    let mut r = recording();
    let effects = r.step("a", RecordEvent::Hidden);
    assert_eq!(effects[0], RecordEffect::StopCapture);
    assert!(!effects.contains(&RecordEffect::DeleteFiles));
    r.step("a", RecordEvent::Finished { duration: 3.1 });
    assert_eq!(phase(&r), Some(RecordPhase::Preview));
    assert_eq!(r.step("a", RecordEvent::Hidden), []);
    assert_eq!(phase(&r), Some(RecordPhase::Preview));
}

#[test]
fn a_window_left_while_recording_says_so() {
    let mut r = recording();
    let effects = r.step("a", RecordEvent::Unfocused);
    let note = "You left the window, so recording stopped";
    assert_eq!(
        effects,
        [
            RecordEffect::StopCapture,
            RecordEffect::Announce(note.into())
        ]
    );
    assert_eq!(r.view(&target("C1")).unwrap().note.as_deref(), Some(note));

    let mut r = asking();
    let effects = r.step("a", RecordEvent::Unfocused);
    assert_eq!(
        effects,
        [RecordEffect::CancelCapture, RecordEffect::DeleteFiles]
    );
}

#[test]
fn a_late_answer_for_an_old_id_starts_nothing() {
    let mut r = asking();
    r.step("a", RecordEvent::Discard);
    assert!(r.begin(&target("C1"), RecordKind::Voice, "b".into()));
    assert!(!r.is_asking("a"));
    assert_eq!(r.step("a", RecordEvent::Started), []);
    assert_eq!(phase(&r), Some(RecordPhase::Asking));
    assert!(r.is_asking("b"));
}

#[test]
fn a_second_capture_is_refused() {
    let mut r = recording();
    assert!(!r.can_record(&target("C2"), true, true));
    assert!(!r.begin(&target("C2"), RecordKind::Voice, "b".into()));
    assert_eq!(r.active(), Some(("a", &target("C1"))));
    r.step("a", RecordEvent::Stop);
    assert!(!r.begin(&target("C2"), RecordKind::Voice, "b".into()));
    r.step("a", RecordEvent::Finished { duration: 3.0 });
    assert!(r.begin(&target("C2"), RecordKind::Voice, "b".into()));
}

#[test]
fn a_composer_with_a_recording_takes_no_second_one() {
    let mut r = preview();
    assert!(!r.can_record(&target("C1"), true, true));
    assert!(!r.begin(&target("C1"), RecordKind::Voice, "b".into()));
    assert!(r.can_record(&target("C2"), true, true));
    assert!(!r.can_record(&target("C2"), false, true), "unsupported");
    assert!(!r.can_record(&target("C2"), true, false), "restoring");
    // A refusal card is no recording: pressing record again replaces it.
    let mut r = after(&[RecordEvent::Refused(DENIED)]);
    assert!(r.begin(&target("C1"), RecordKind::Voice, "b".into()));
    assert_eq!(phase(&r), Some(RecordPhase::Asking));
}

#[test]
fn attached_files_that_cannot_go_hold_the_recording_back() {
    let t = target("C1");
    assert!(preview().can_send(&t, Some(true), false));
    assert!(!preview().can_send(&t, Some(false), true));
    assert!(!recording().can_send(&t, Some(true), true));
}

#[test]
fn a_send_whose_core_is_gone_is_a_preview_again() {
    let mut r = preview();
    r.step("a", RecordEvent::Send);
    r.release_sends("T2");
    assert_eq!(phase(&r), Some(RecordPhase::Sending));
    r.release_sends("T1");
    assert_eq!(phase(&r), Some(RecordPhase::Preview));
    // Only a send is released.
    let mut r = recording();
    r.release_sends("T1");
    assert_eq!(phase(&r), Some(RecordPhase::Recording));
}

#[test]
fn send_and_schedule_are_gated_by_the_recording() {
    let cases = [
        (Records::default(), [false, true], true),
        (asking(), [false, false], false),
        (recording(), [false, false], false),
        (preview(), [true, true], false),
        (after(&[RecordEvent::Refused(DENIED)]), [false, true], true),
    ];
    for (r, send, schedule) in cases {
        let t = target("C1");
        let text = [false, true].map(|has_text| r.can_send(&t, None, has_text));
        assert_eq!(text, send);
        assert_eq!(r.can_schedule(&t, true), schedule);
        assert!(!r.can_schedule(&t, false));
    }
}

#[test]
fn an_interruption_keeps_what_was_saved_with_its_text() {
    let text = "The microphone changed, so recording stopped";
    for mut r in [recording(), asking()] {
        let effects = r.step("a", RecordEvent::Interrupted { duration: 2.0 });
        assert!(effects.contains(&RecordEffect::StopCapture));
        assert!(!effects.contains(&RecordEffect::DeleteFiles));
        let view = r.view(&target("C1")).unwrap();
        assert_eq!(view.phase, RecordPhase::Preview);
        assert_eq!(view.note.as_deref(), Some(text));
        assert_eq!(view.time, "0:02");
    }
}

#[test]
fn a_failed_send_keeps_the_recording_and_send_goes_again() {
    let mut r = preview();
    r.step("a", RecordEvent::Send);
    assert_eq!(phase(&r), Some(RecordPhase::Sending));
    let effects = r.step("a", RecordEvent::SendFailed("Offline".into()));
    let said = "Couldn't send the recording: Offline".into();
    assert_eq!(
        effects,
        [RecordEffect::Announce(said)],
        "a screen reader hears it"
    );
    assert_eq!(phase(&r), Some(RecordPhase::Failed("Offline".into())));
    r.step("a", RecordEvent::Send);
    assert_eq!(phase(&r), Some(RecordPhase::Sending));
    let effects = r.step("a", RecordEvent::Sent);
    assert!(effects.contains(&RecordEffect::DeleteFiles));
    assert!(effects.contains(&RecordEffect::Announce("Recording sent".into())));
    assert_eq!(phase(&r), None);
}

#[test]
fn dismiss_clears_a_refusal() {
    let mut r = after(&[RecordEvent::Refused(DENIED)]);
    assert_eq!(phase(&r), Some(RecordPhase::Refused(DENIED)));
    assert!(r.active().is_none());
    assert_eq!(r.step("a", RecordEvent::Dismiss), []);
    assert_eq!(phase(&r), None);
}

#[test]
fn live_bars_show_the_last_32_levels() {
    let mut r = recording();
    let bars = r.view(&target("C1")).unwrap().live_bars;
    assert_eq!(bars, [0.0; 32]);
    r.step("a", RecordEvent::Level(1.0));
    let bars = r.view(&target("C1")).unwrap().live_bars;
    assert_eq!((bars.len(), bars[30], bars[31]), (32, 0.0, 1.0));
    for _ in 0..40 {
        r.step("a", RecordEvent::Level(0.2));
    }
    let view = r.view(&target("C1")).unwrap();
    assert!(view.live_bars.iter().all(|b| *b == 51.0 / 255.0));
    assert_eq!(view.preview_bars.len(), 32);
    assert_eq!(view.preview_bars[0], 1.0);
    assert_eq!(r.saved("a").unwrap().1.len(), 41);
}

#[test]
fn retry_after_a_failed_start_begins_a_new_id() {
    let mut r = after(&[RecordEvent::Refused(START_FAILED)]);
    r.step("a", RecordEvent::Retry);
    let (id, at) = r.active().unwrap();
    assert_ne!(id, "a");
    assert_eq!(at, &target("C1"));
    let id = id.to_string();
    assert!(r.is_asking(&id));
    // Only a failed start has "Try again".
    let mut r = after(&[RecordEvent::Refused(DENIED)]);
    r.step("a", RecordEvent::Retry);
    assert!(r.active().is_none());
}

fn entry(id: &str, composer: &str) -> Entry {
    Entry {
        id: id.into(),
        target: target(composer),
        kind: RecordKind::Voice,
        file_name: format!("{id}.m4a"),
        path: format!("/nowhere/{id}.m4a").into(),
        duration: 12.0,
        levels: vec![10, 200],
        finished: true,
        send_started: false,
    }
}

#[test]
fn a_restored_entry_opens_in_preview() {
    let mut r = Records::default();
    r.restore(entry("a", "C1"));
    r.restore(entry("a", "C1"));
    r.restore(entry("b", "C1"));
    let view = r.view(&target("C1")).unwrap();
    assert_eq!((view.id.as_str(), view.phase), ("a", RecordPhase::Preview));
    assert_eq!(view.time, "0:12");
    assert_eq!(view.label, "Voice clip, 0:12");
    assert_eq!(view.remove_label, "Remove voice clip");
    assert!(r.active().is_none());
    // A second file of one composer is not lost: it shows after the first.
    r.step("a", RecordEvent::Discard);
    assert_eq!(r.view(&target("C1")).unwrap().id, "b");
    r.step("b", RecordEvent::Discard);
    assert!(r.view(&target("C1")).is_none());
    // After a crash no length was kept: not zero, unknown.
    let mut crashed = entry("c", "C1");
    crashed.duration = 0.0;
    r.restore(crashed);
    assert_eq!(r.view(&target("C1")).unwrap().duration, None);
}

#[test]
fn sign_out_drops_only_that_teams_recordings() {
    let mut r = recording();
    let mut other = entry("b", "C1");
    other.target.team = "T2".into();
    r.restore(other);
    let out = r.sign_out("T1");
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, "a");
    assert_eq!(
        out[0].1,
        [RecordEffect::CancelCapture, RecordEffect::DeleteFiles]
    );
    assert!(r.view(&target("C1")).is_none());
    assert!(r.saved("b").is_some());
}

#[test]
fn recorder_shown_is_false_for_each_hidden_case() {
    let view = ViewState {
        status: crate::Status::Ready,
        team_id: "T1".into(),
        open: ConvView {
            selected: Some("C1".into()),
            thread: Some(ThreadView {
                channel: "C1".into(),
                root_ts: "1.5".into(),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..ViewState::default()
    };
    let channel = target("C1");
    let thread = target("C1:1.5");
    let none = ScreenFlags::default();
    assert!(recorder_shown(&view, &channel, none));
    assert!(recorder_shown(&view, &thread, none));
    // The "Files and links" tab hides the channel's box, not the thread's.
    let tab = ViewState {
        open: ConvView {
            channel_tab: crate::ChannelTab::Files,
            ..view.open.clone()
        },
        ..view.clone()
    };
    assert!(!recorder_shown(&tab, &channel, none));
    assert!(recorder_shown(&tab, &thread, none));
    let flags: [(ScreenFlags, bool); 8] = [
        (
            ScreenFlags {
                new_message: true,
                ..none
            },
            true,
        ),
        (
            ScreenFlags {
                thread_full: true,
                ..none
            },
            true,
        ),
        (
            ScreenFlags {
                sign_in: true,
                ..none
            },
            false,
        ),
        (
            ScreenFlags {
                window_hidden: true,
                ..none
            },
            false,
        ),
        (
            ScreenFlags {
                window_closed: true,
                ..none
            },
            false,
        ),
        (ScreenFlags { away: true, ..none }, false),
        (
            ScreenFlags {
                viewer: true,
                ..none
            },
            false,
        ),
        (
            ScreenFlags {
                picker: true,
                ..none
            },
            false,
        ),
    ];
    for (f, thread_shown) in flags {
        assert!(!recorder_shown(&view, &channel, f), "{f:?}");
        assert_eq!(recorder_shown(&view, &thread, f), thread_shown, "{f:?}");
    }
    let closing = ScreenFlags {
        thread_closing: true,
        ..none
    };
    assert!(!recorder_shown(&view, &thread, closing));
    assert!(recorder_shown(&view, &channel, closing));
    let changed = |change: &dyn Fn(&mut ViewState)| {
        let mut v = view.clone();
        change(&mut v);
        (
            recorder_shown(&v, &channel, none),
            recorder_shown(&v, &thread, none),
        )
    };
    assert_eq!(changed(&|v| v.team_id = "T2".into()), (false, false));
    assert_eq!(changed(&|v| v.selected = Some("C2".into())), (false, true));
    assert_eq!(changed(&|v| v.thread = None), (true, false));
    // A bar stands where the box would be, in each pane by itself.
    let bar = crate::ComposerBar::Join(crate::JoinBar {
        channel: "C1".into(),
        name: "general".into(),
        private: false,
        joining: false,
        button_label: String::new(),
    });
    assert_eq!(
        changed(&|v| v.composer_bar = Some(bar.clone())),
        (false, true)
    );
    let barred = |v: &mut ViewState| {
        v.thread.as_mut().unwrap().composer_bar = Some(bar.clone());
    };
    assert_eq!(changed(&barred), (true, false));
    let signed_out = crate::Status::SignedOut { by_user: false };
    assert_eq!(changed(&|v| v.status = signed_out.clone()), (false, false));
    assert_eq!(
        changed(&|v| v.status = crate::Status::NoSession),
        (false, false)
    );
    let pane = std::sync::Arc::new(ViewData {
        kind: ViewKind::Threads,
        state: ViewStatus::Ready,
        body: ViewBody::None,
    });
    assert_eq!(changed(&|v| v.view = Some(pane.clone())), (false, true));
    assert_eq!(
        changed(&|v| v.search = Some(Default::default())),
        (false, true)
    );
}

#[test]
fn capture_states_and_errors_map_to_events() {
    let voice = RecordKind::Voice;
    let map = |s: CaptureState| capture_event(&s, voice, 4.0);
    assert_eq!(map(CaptureState::Idle), None);
    assert_eq!(map(CaptureState::Starting), None);
    assert_eq!(map(CaptureState::Paused), None);
    assert_eq!(map(CaptureState::Recording), Some(RecordEvent::Started));
    assert_eq!(
        map(CaptureState::Stopped),
        Some(RecordEvent::Finished { duration: 4.0 })
    );
    assert_eq!(
        map(CaptureState::Interrupted("the microphone went away".into())),
        Some(RecordEvent::Interrupted { duration: 4.0 })
    );
    // Rune's texts at the pinned rev.
    let errors = [
        (
            "microphone access is denied: allow it in System Settings > Privacy & Security > Microphone",
            Fault::Denied(voice),
        ),
        (
            "microphone access is restricted on this device",
            Fault::Restricted(voice),
        ),
        ("no microphone is connected", Fault::NoDevice(voice)),
        (
            "couldn't start recording from the microphone",
            Fault::StartFailed(voice),
        ),
    ];
    for (text, fault) in errors {
        assert_eq!(
            map(CaptureState::Failed(text.into())),
            Some(RecordEvent::Refused(fault)),
            "{text}"
        );
    }
}

#[test]
fn each_fault_has_its_buttons() {
    use CardButton::{Dismiss, OpenSettings, Retry};
    let voice = RecordKind::Voice;
    let cases: [(Fault, &[CardButton]); 5] = [
        (DENIED, &[OpenSettings, Dismiss]),
        (Fault::Restricted(voice), &[Dismiss]),
        (Fault::NoDevice(voice), &[Dismiss]),
        (START_FAILED, &[Retry, Dismiss]),
        (Fault::DiskFull, &[Dismiss]),
    ];
    for (fault, buttons) in cases {
        assert_eq!(card("macos", fault).buttons, buttons, "{fault:?}");
    }
}

#[test]
fn free_space_floors() {
    assert!(enough_space(RecordKind::Voice, None));
    assert!(enough_space(RecordKind::Voice, Some(50_000_000)));
    assert!(!enough_space(RecordKind::Voice, Some(49_999_999)));
    assert!(!enough_space(RecordKind::Video, Some(499_999_999)));
    assert_eq!(target("C1:1.5").channel(), "C1");
}

fn view_of(team: &str, status: crate::Status) -> crate::ViewState {
    crate::ViewState {
        team_id: team.into(),
        workspace_name: format!("Team {team}"),
        status,
        conversations: std::sync::Arc::new(["C1".to_string()].into()),
        ..Default::default()
    }
}

#[test]
fn the_launch_message_waits_and_counts_what_is_signed_in() {
    use crate::Status::{Loading, NoSession, Ready};
    let of = |id: &str, team: &str| {
        let mut e = entry(id, "C1");
        e.target.team = team.into();
        e
    };
    let mut r = Records::default();
    let ready = view_of("T1", Ready);
    assert_eq!(r.take_launch_message(&ready, &[&ready]), None);
    r.restore_all(Restored {
        entries: vec![of("a", "T1"), of("b", "T1"), of("c", "T2"), of("d", "T3")],
        unread: false,
    });
    let (loading, out) = (view_of("T2", Loading), view_of("T3", NoSession));
    assert_eq!(r.take_launch_message(&loading, &[&ready, &loading]), None);
    assert_eq!(r.take_launch_message(&ready, &[&ready, &loading]), None);
    // One that went meanwhile is not counted, nor is a workspace that is signed out.
    r.step("a", RecordEvent::Discard);
    let other = view_of("T2", Ready);
    let (text, toast) = r
        .take_launch_message(&ready, &[&ready, &other, &out])
        .unwrap();
    let newest = of("c", "T2").target;
    let open = crate::Command::ShowOpenToast {
        text: text.clone(),
        target: newest,
    };
    assert_eq!(toast, open, "the newest");
    assert!(
        text.contains("(Team T2)") && text.contains(" 1 more"),
        "{text}"
    );
    assert_eq!(r.take_launch_message(&ready, &[&ready, &other, &out]), None);
    // Its own is named once it is signed in.
    let back = view_of("T3", Ready);
    assert!(r.take_launch_message(&ready, &[&ready, &back]).is_some());
}

#[test]
fn a_message_names_the_thread_and_among_several_the_workspace() {
    use crate::Status::{NoSession, Ready};
    let design = crate::demo::conv("C1", "design", slack_store::ConversationKind::Channel);
    let names = crate::PillNames::build(&Default::default(), &[design], Default::default());
    let mut here = view_of("T1", Ready);
    here.pill_names = std::sync::Arc::new(names);
    let (other, out) = (view_of("T2", Ready), view_of("T3", NoSession));
    let said = |views: &[&crate::ViewState], composer| match send_failed_toast(
        views,
        target(composer),
        "It is empty.",
    ) {
        crate::Command::ShowOpenToast { text, .. } => text,
        other => panic!("{other:?}"),
    };
    let failed = "Couldn't send the recording in";
    assert_eq!(
        said(&[&here], "C1"),
        format!("{failed} #design. It is empty.")
    );
    assert_eq!(
        said(&[&here, &out], "C1:1.5"),
        format!("{failed} a thread in #design. It is empty.")
    );
    assert_eq!(
        said(&[&here, &other], "C1:1.5"),
        format!("{failed} a thread in #design (Team T1). It is empty.")
    );
}

#[test]
fn open_is_offered_only_where_the_conversation_can_be_opened() {
    use crate::Command::{ShowOpenToast, ShowToast};
    let view = view_of("T1", crate::Status::Ready);
    // Slack ended this one's session; its conversations are still listed.
    let ended = view_of("T3", crate::Status::SignedOut { by_user: false });
    // Left or removed, its thread, and a workspace that is gone or signed out.
    let mut gone = target("C1");
    gone.team = "T9".into();
    let mut signed_out = target("C1");
    signed_out.team = "T3".into();
    for (target, opens) in [
        (target("C1"), true),
        (target("C1:1.5"), true),
        (target("C2"), false),
        (target("C2:1.5"), false),
        (gone, false),
        (signed_out, false),
    ] {
        let toast = send_failed_toast(&[&view, &ended], target.clone(), "It is empty.");
        match toast {
            ShowOpenToast { target: at, .. } => assert!(opens && at == target, "{target:?}"),
            ShowToast { .. } => assert!(!opens, "{target:?}"),
            other => panic!("{other:?}"),
        }
        if target.team != view.team_id {
            continue;
        }
        let mut r = Records::default();
        r.restore_all(Restored {
            entries: vec![entry("a", &target.composer)],
            unread: false,
        });
        let (text, toast) = r.take_launch_message(&view, &[&view]).unwrap();
        let expected = if opens {
            ShowOpenToast { text, target }
        } else {
            ShowToast { text }
        };
        assert_eq!(toast, expected);
    }
}

const MAYBE: &str =
    "This may have been sent already. Check the conversation before you send it again.";

fn started(id: &str, composer: &str) -> Entry {
    Entry {
        send_started: true,
        ..entry(id, composer)
    }
}

#[test]
fn a_recording_whose_send_started_says_it_may_have_gone() {
    let mut r = Records::default();
    r.restore(entry("a", "C1"));
    r.restore(started("b", "C2"));
    assert_eq!(r.view(&target("C1")).unwrap().note, None);
    let note = |r: &Records| r.view(&target("C2")).unwrap().note;
    assert_eq!(note(&r).as_deref(), Some(MAYBE));
    // While it is sent, and after a failure, the card says how that goes instead.
    r.step("b", RecordEvent::Send);
    assert_eq!(note(&r), None);
    r.step("b", RecordEvent::SendFailed("It is empty.".into()));
    assert_eq!(note(&r), None);
}

#[test]
fn the_launch_message_of_one_recording_says_it_may_have_gone() {
    let view = ViewState {
        status: crate::Status::Ready,
        team_id: "T1".into(),
        ..ViewState::default()
    };
    let said = |entries: Vec<Entry>| {
        let mut r = Records::default();
        r.restore_all(Restored {
            entries,
            unread: false,
        });
        r.take_launch_message(&view, &[&view]).unwrap().0
    };
    let one = said(vec![started("a", "C1")]);
    assert!(one.ends_with(". It may have been sent already."), "{one}");
    let never = said(vec![entry("a", "C1")]);
    assert!(!never.contains("may have"), "{never}");
    let two = said(vec![started("a", "C1"), started("b", "C2")]);
    assert!(!two.contains("may have"), "{two}");
}
