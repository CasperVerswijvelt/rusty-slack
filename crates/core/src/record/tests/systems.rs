//! What differs per system: the words, the file and what cannot be done.

use super::*;

const SYSTEMS: [&str; 3] = ["macos", "windows", "linux"];

#[test]
fn a_voice_recording_is_wav_on_linux_only() {
    assert_eq!(SYSTEMS.map(voice_ext), ["m4a", "m4a", "wav"]);
    assert_eq!(SYSTEMS.map(video_supported), [true, false, false]);
}

#[test]
fn a_refusal_names_the_systems_own_settings() {
    use CardButton::{Dismiss, OpenSettings};
    let mac = card("macos", DENIED);
    assert_eq!(
        mac.detail,
        Some("Allow it in System Settings, then try again.")
    );
    assert_eq!(OpenSettings.label("macos"), "Open System Settings");

    let windows = card("windows", DENIED);
    assert_eq!(
        windows.detail,
        Some("Allow it in Settings (Privacy & security > Microphone), then try again.")
    );
    assert_eq!(windows.buttons, [OpenSettings, Dismiss]);
    assert_eq!(OpenSettings.label("windows"), "Open Settings");

    // No settings to open.
    assert_eq!(card("linux", DENIED).buttons, [Dismiss]);

    let restricted = Fault::Restricted(RecordKind::Voice);
    let faults = [
        DENIED,
        START_FAILED,
        restricted,
        Fault::NoEncoder,
        Fault::Unsupported,
    ];
    for os in ["windows", "linux"] {
        for fault in faults {
            let card = card(os, fault);
            let words = format!("{} {}", card.title, card.detail.unwrap_or_default());
            assert!(!words.contains("System Settings"), "{os}: {words}");
            assert!(!words.contains("This Mac"), "{os}: {words}");
        }
    }
}

#[test]
fn what_cannot_record_at_all_says_so() {
    let voice = RecordKind::Voice;
    let fault = |text: &str| capture_event(&CaptureState::Failed(text.into()), voice, 0.0);
    let refused = |fault| Some(RecordEvent::Refused(fault));
    // Rune's texts at the pinned rev.
    for text in [
        "Media Foundation isn't installed (a Windows N edition without the Media Feature Pack)",
        "couldn't add AAC stream to sink writer: not found",
        "couldn't set PCM input type on sink writer: not found",
    ] {
        assert_eq!(fault(text), refused(Fault::NoEncoder), "{text}");
    }
    let no_libraries = "couldn't start recording from the microphone: PulseAudio: could not \
        load libpulse-simple.so.0: missing; ALSA: could not load libasound.so.2: missing";
    assert_eq!(fault(no_libraries), refused(Fault::Unsupported));
    // A refusal of the server is the card of a refusal.
    let denied = "couldn't start recording from the microphone: PulseAudio: pa_simple_new \
        failed: Access denied; ALSA: No such file or directory";
    assert_eq!(fault(denied), refused(DENIED));
    // Only Rune's own texts name an encoder, not a folder or a write that does.
    for text in [
        r"couldn't create C:\Users\ISAAC\AppData\a.m4a: The system cannot find the path.",
        "couldn't write AAC sample: the disk is full",
        "couldn't create Media Foundation sample: out of memory",
    ] {
        assert_eq!(fault(text), refused(START_FAILED), "{text}");
    }
    // A server that is not there is a failed start, which can be tried again.
    let refusing = "couldn't start recording from the microphone: PulseAudio: pa_simple_new \
        failed: Connection refused; ALSA: No such file or directory";
    assert_eq!(fault(refusing), refused(START_FAILED));
    assert_eq!(card("linux", Fault::Unsupported).title, UNSUPPORTED_HELP);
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
