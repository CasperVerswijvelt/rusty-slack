//! Playing the app's own notification sounds. The real player exists only in a run a person
//! started on a real account: never in the demo, a snap, a test or under Claude Code.

use crate::notify::real_allowed;
use crate::startup::RunMode;
use crate::ui::motion::Motion;
use rune::{AudioClip, AudioClipPlayer};
use slack_core::{SOUND_RATE, Sound};
use std::ffi::OsString;
use std::sync::Arc;
#[cfg(feature = "test-support")]
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Instant;

/// Where our sounds go.
pub trait SoundPlayer: Send + Sync {
    /// Plays one of our sounds, without waiting for it.
    fn play(&self, sound: Sound);
    /// Whether this reaches the speakers.
    fn is_real(&self) -> bool {
        false
    }
}

/// Plays nothing.
pub struct SilentPlayer;

impl SoundPlayer for SilentPlayer {
    fn play(&self, _: Sound) {}
}

/// Keeps what was played, for tests. Clones share the record.
#[cfg(feature = "test-support")]
#[derive(Clone, Default)]
pub struct RecordingPlayer(Arc<Mutex<Vec<Sound>>>);

#[cfg(feature = "test-support")]
impl RecordingPlayer {
    pub fn played(&self) -> Vec<Sound> {
        self.0.lock().unwrap().clone()
    }
}

#[cfg(feature = "test-support")]
impl SoundPlayer for RecordingPlayer {
    fn play(&self, sound: Sound) {
        self.0.lock().unwrap().push(sound);
    }
}

/// Plays on a thread of its own, one sound at a time: opening the output can take seconds.
/// Only [`player_for`] builds one.
struct RealPlayer(mpsc::Sender<Sound>);

impl RealPlayer {
    fn new() -> Self {
        let (send, asked) = mpsc::channel::<Sound>();
        // Without the thread the app stays quiet.
        let _ = std::thread::Builder::new()
            .name("sound".into())
            .spawn(move || {
                while let Ok(mut sound) = asked.recv() {
                    // Of those asked for while one played, the newest.
                    while let Ok(newer) = asked.try_recv() {
                        sound = newer;
                    }
                    play_to_end(sound);
                }
            });
        RealPlayer(send)
    }
}

impl SoundPlayer for RealPlayer {
    fn play(&self, sound: Sound) {
        let _ = self.0.send(sound);
    }

    fn is_real(&self) -> bool {
        true
    }
}

/// Opens the default output, plays `sound` and releases the output. Without a device, or with
/// one that fails, nothing is heard.
fn play_to_end(sound: Sound) {
    let Ok(clip) = AudioClip::from_pcm_f32(SOUND_RATE, 1, sound.samples()) else {
        return;
    };
    let deadline = clip.duration() + Motion::SOUND_GRACE;
    let Ok(player) = AudioClipPlayer::open(clip) else {
        return;
    };
    player.play();
    let started = Instant::now();
    while player.is_playing() && started.elapsed() < deadline {
        std::thread::sleep(Motion::SOUND_POLL);
    }
}

/// The player for this run: real only where a notification may be real too, and not in the demo.
pub fn player_for(env: impl Fn(&str) -> Option<OsString>, mode: RunMode) -> Arc<dyn SoundPlayer> {
    if !mode.demo && real_allowed(env, mode) {
        Arc::new(RealPlayer::new())
    } else {
        Arc::new(SilentPlayer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_real_player_under_claude_code_headless_or_in_the_demo() {
        let claude = |k: &str| (k == "CLAUDECODE").then(|| OsString::from("1"));
        let person = |_: &str| None;
        let run = RunMode {
            demo: false,
            headless: false,
        };
        let demo = RunMode { demo: true, ..run };
        let headless = RunMode {
            headless: true,
            ..run
        };
        assert!(!player_for(claude, run).is_real());
        assert!(!player_for(person, demo).is_real());
        assert!(!player_for(person, headless).is_real());
    }
}
