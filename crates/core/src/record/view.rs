//! What the app draws of a recording, and what it asks before doing something.

use super::{
    Fault, MAYBE_SENT_NOTE, RecordEvent, RecordKind, RecordPhase, RecordTarget, Records,
    VIDEO_CLIPS_AVAILABLE,
};
use crate::ViewState;
use crate::clip::{WAVE_BARS, time_label, wave_bars};
use crate::header::APP_NAME;

pub const RECORD_AUDIO_LABEL: &str = "Record audio clip";
pub const RECORD_VIDEO_LABEL: &str = "Record video clip";
pub const STOP_LABEL: &str = "Stop recording";
pub const DISMISS_LABEL: &str = "Dismiss";
/// Why the record buttons are off on a system without recording.
pub const UNSUPPORTED_HELP: &str = "Recording isn't available on this system yet";
/// Why the video buttons are off.
pub const VIDEO_HELP: &str = "Video clips are not available yet";

/// Whether this run may record video: the demo, and a real account once
/// [`VIDEO_CLIPS_AVAILABLE`] is on.
pub fn video_available(demo: bool) -> bool {
    demo || VIDEO_CLIPS_AVAILABLE
}

/// Whether this system can record video at all. Elsewhere its button is off, also in the demo.
pub fn video_supported(os: &str) -> bool {
    os == "macos"
}

/// The extension of a voice recording: Linux has no AAC encoder.
pub fn voice_ext(os: &str) -> &'static str {
    match os {
        "linux" => "wav",
        _ => "m4a",
    }
}

/// Free space a recording needs to start.
const VOICE_FLOOR: u64 = 50_000_000;
const VIDEO_FLOOR: u64 = 500_000_000;

/// A composer's recording, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordView {
    /// What [`Records::step`] takes.
    pub id: String,
    pub phase: RecordPhase,
    pub kind: RecordKind,
    /// "0:12".
    pub time: String,
    /// "voice clip": what its play button and position bar are called after.
    pub name: &'static str,
    /// Seconds; `None` when it was not kept (a crash), so the player's is the one to show.
    pub duration: Option<f64>,
    /// What the panel is called: "Recording, 0:12". While asking it is also what it shows.
    pub label: String,
    /// What the bin is called.
    pub remove_label: &'static str,
    /// The last [`WAVE_BARS`] levels, 0 to 1, newest last.
    pub live_bars: Vec<f32>,
    /// The whole recording's waveform; empty without levels.
    pub preview_bars: Vec<f32>,
    /// Why it stopped, when the user did not stop it.
    pub note: Option<String>,
}

impl Records {
    /// The recording or refusal card of `target`.
    pub fn view(&self, target: &RecordTarget) -> Option<RecordView> {
        use RecordPhase as P;
        let r = self.of(target)?;
        let time = time_label(r.elapsed);
        let (clip, name) = match r.kind {
            RecordKind::Voice => ("Voice clip", "voice clip"),
            RecordKind::Video => ("Video clip", "video clip"),
        };
        let label = match &r.phase {
            P::Asking if r.granted => "Starting".to_string(),
            P::Asking => "Waiting for permission".to_string(),
            P::Recording | P::Finishing => format!("Recording, {time}"),
            P::Preview | P::Failed(_) => format!("{clip}, {time}"),
            P::Sending => format!("Sending {name}, {time}"),
            P::Refused(fault) => card(std::env::consts::OS, *fault).title,
        };
        let remove_label = match (&r.phase, r.kind) {
            (P::Asking | P::Recording | P::Finishing, _) => "Discard recording",
            (P::Refused(_), _) => DISMISS_LABEL,
            (_, RecordKind::Voice) => "Remove voice clip",
            (_, RecordKind::Video) => "Remove video clip",
        };
        let skip = r.levels.len().saturating_sub(WAVE_BARS);
        let mut live_bars = vec![0.0; WAVE_BARS - (r.levels.len() - skip)];
        live_bars.extend(r.levels[skip..].iter().map(|l| f32::from(*l) / 255.0));
        Some(RecordView {
            id: r.id.clone(),
            phase: r.phase.clone(),
            kind: r.kind,
            time,
            name,
            duration: (r.elapsed > 0.0).then_some(r.elapsed),
            label,
            remove_label,
            live_bars,
            preview_bars: wave_bars(&r.levels, WAVE_BARS),
            // While a send runs or after it failed, the card says how that goes.
            note: (r.note.clone()).filter(|n| r.phase == P::Preview || n != MAYBE_SENT_NOTE),
        })
    }
}

/// A button of a refusal card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardButton {
    OpenSettings,
    /// [`RecordEvent::Retry`].
    Retry,
    /// [`RecordEvent::Dismiss`].
    Dismiss,
}

impl CardButton {
    /// `os` as [`std::env::consts::OS`] names it.
    pub fn label(self, os: &str) -> &'static str {
        match self {
            CardButton::OpenSettings if os == "windows" => "Open Settings",
            CardButton::OpenSettings => "Open System Settings",
            CardButton::Retry => "Try again",
            CardButton::Dismiss => DISMISS_LABEL,
        }
    }
}

/// The card of a refusal.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub title: String,
    pub detail: Option<&'static str>,
    pub buttons: &'static [CardButton],
}

/// `os` as [`std::env::consts::OS`] names it: each system has its own settings and names.
pub fn card(os: &str, fault: Fault) -> Card {
    use CardButton::{Dismiss, OpenSettings, Retry};
    let device = |kind| match kind {
        RecordKind::Voice => "microphone",
        RecordKind::Video => "camera",
    };
    let cant = |kind| format!("{APP_NAME} can't use the {}", device(kind));
    let (title, detail, buttons): (_, _, &[CardButton]) = match fault {
        Fault::Denied(k) => match os {
            "windows" => (
                cant(k),
                Some("Allow it in Settings (Privacy & security > Microphone), then try again."),
                &[OpenSettings, Dismiss],
            ),
            // No settings of one kind to open.
            "linux" => (
                cant(k),
                Some("Allow it to use the microphone, then try again."),
                &[Dismiss],
            ),
            _ => (
                cant(k),
                Some("Allow it in System Settings, then try again."),
                &[OpenSettings, Dismiss],
            ),
        },
        // Linux has no such answer.
        Fault::Restricted(k) => {
            let detail = match os {
                "windows" => Some("This PC doesn't allow it."),
                "linux" => None,
                _ => Some("This Mac doesn't allow it."),
            };
            (cant(k), detail, &[Dismiss])
        }
        Fault::NoDevice(k) => (format!("No {} found", device(k)), None, &[Dismiss]),
        Fault::StartFailed(k) => (
            format!("Couldn't start the {}", device(k)),
            None,
            &[Retry, Dismiss],
        ),
        Fault::DiskFull => (
            "Not enough free space to record".to_string(),
            None,
            &[Dismiss],
        ),
        Fault::NoEncoder => (
            format!("{APP_NAME} can't record"),
            Some(
                "Windows has no audio encoder here. Install the Media Feature Pack, \
                 then restart the app.",
            ),
            &[Dismiss],
        ),
        Fault::Unsupported => (UNSUPPORTED_HELP.to_string(), None, &[Dismiss]),
    };
    Card {
        title,
        detail,
        buttons,
    }
}

/// The device recorder's state, as the app reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum CaptureState {
    Idle,
    Starting,
    Recording,
    Paused,
    Stopped,
    Interrupted(String),
    /// The recorder's error text.
    Failed(String),
}

/// What a poll of the device means for its recording of `kind`, `elapsed` seconds in.
pub fn capture_event(state: &CaptureState, kind: RecordKind, elapsed: f64) -> Option<RecordEvent> {
    Some(match state {
        CaptureState::Idle | CaptureState::Starting | CaptureState::Paused => return None,
        CaptureState::Recording => RecordEvent::Started,
        CaptureState::Stopped => RecordEvent::Finished { duration: elapsed },
        CaptureState::Interrupted(_) => RecordEvent::Interrupted { duration: elapsed },
        CaptureState::Failed(error) => RecordEvent::Refused(fault_of(error, kind)),
    })
}

/// The fault behind the recorder's error text: Rune's for a voice clip, `slack-camera`'s for a
/// video, which needs the microphone too.
fn fault_of(error: &str, kind: RecordKind) -> Fault {
    if error.contains("no microphone is connected") {
        Fault::NoDevice(RecordKind::Voice)
    } else if error.contains("no camera is connected") {
        Fault::NoDevice(RecordKind::Video)
    // PulseAudio's words for a server that refuses.
    } else if error.contains("access is denied")
        || error.contains("PulseAudio: pa_simple_new failed: Access denied")
    {
        Fault::Denied(kind)
    } else if error.contains("access is restricted") {
        Fault::Restricted(kind)
    // Rune's Windows recorder without its encoder, before it opens the microphone or when it
    // sets up the file. From the start of the text: a file's path can hold any word.
    } else if [
        "Media Foundation isn't installed",
        "couldn't add AAC stream to sink writer",
        "couldn't set PCM input type on sink writer",
    ]
    .iter()
    .any(|start| error.starts_with(start))
    {
        Fault::NoEncoder
    } else if error.contains("libpulse-simple.so") && error.contains("libasound.so") {
        Fault::Unsupported
    } else {
        Fault::StartFailed(kind)
    }
}

/// What the app knows of the screen and the view does not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScreenFlags {
    /// The New message pane covers the channel.
    pub new_message: bool,
    /// The thread takes the whole message area.
    pub thread_full: bool,
    /// The sign-in screen is up.
    pub sign_in: bool,
    /// Minimized, hidden or fully covered.
    pub window_hidden: bool,
    pub window_closed: bool,
    /// Asleep, screen locked or another user's session.
    pub away: bool,
    /// The image viewer or the large clip view covers the window.
    pub viewer: bool,
    /// The emoji and GIF picker opened from the recording's own message box: it covers the card.
    pub picker: bool,
    /// The thread pane is on its way out: core still has the thread.
    pub thread_closing: bool,
    /// The thread's box is on a card of the Threads view.
    pub card_box: bool,
}

/// The message box of `target` is on screen, going by the active workspace's view `v`. A
/// recording goes on only while it is.
pub fn recorder_shown(v: &ViewState, target: &RecordTarget, flags: ScreenFlags) -> bool {
    let signed_out = !v.status.signed_in();
    let gone = flags.sign_in
        || flags.window_hidden
        || flags.window_closed
        || flags.away
        || flags.viewer
        || flags.picker;
    if signed_out || gone || v.team_id != target.team {
        return false;
    }
    match crate::drafts::split_composer_key(&target.composer) {
        // A view or the search results leave the thread beside them.
        (channel, Some(root)) => {
            let open = v.thread.as_ref();
            let here = |t: &crate::ThreadView| {
                t.channel == channel && t.root_ts == root && t.composer_bar.is_none()
            };
            flags.card_box || !flags.thread_closing && open.is_some_and(here)
        }
        (channel, None) => {
            v.selected.as_deref() == Some(channel)
                && v.view.is_none()
                && v.search.is_none()
                && v.channel_tab == crate::ChannelTab::Messages
                // A bar stands where the box would be.
                && v.composer_bar.is_none()
                && !flags.new_message
                && !flags.thread_full
        }
    }
}

/// There is room to start a recording of `kind`; an unknown free space never refuses.
pub fn enough_space(kind: RecordKind, free: Option<u64>) -> bool {
    let floor = match kind {
        RecordKind::Voice => VOICE_FLOOR,
        RecordKind::Video => VIDEO_FLOOR,
    };
    free.is_none_or(|bytes| bytes >= floor)
}
