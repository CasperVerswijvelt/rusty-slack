//! Notification choices kept on this computer, and the app's own notification sounds: short
//! decaying tones computed here, so there are no sound files (our own work, the repo's MIT
//! licence).

use crate::notify::NotifyKind;
use serde::Serialize;
use serde_json::Value;

/// The rate of [`Sound::samples`], one channel.
pub const SOUND_RATE: u32 = 44_100;

/// The loudest sample of a sound.
const PEAK: f32 = 0.4;

/// What a message of yours going out sounds like.
pub const SEND_SOUND: Sound = Sound::Pop;

/// What a notification sounds like.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    /// The system plays its own with the notification.
    #[default]
    System,
    None,
    Ping,
    Chime,
    Knock,
    Pop,
}

/// The sound for each [`NotifyKind`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SoundChoices {
    pub direct: Sound,
    pub mention: Sound,
    pub other: Sound,
    /// For a VIP's messages, whatever the kind; `None`: the same as other messages.
    pub vip: Option<Sound>,
}

impl SoundChoices {
    pub fn set(&mut self, kind: NotifyKind, sound: Sound) {
        match kind {
            NotifyKind::Direct => self.direct = sound,
            NotifyKind::Mention => self.mention = sound,
            NotifyKind::Other => self.other = sound,
        }
    }

    /// The sound of a message of this kind, `from_vip` when a VIP wrote it.
    pub(crate) fn for_message(&self, kind: NotifyKind, from_vip: bool) -> Sound {
        match self.vip {
            Some(sound) if from_vip => sound,
            _ => self.of(kind),
        }
    }

    pub fn of(&self, kind: NotifyKind) -> Sound {
        match kind {
            NotifyKind::Direct => self.direct,
            NotifyKind::Mention => self.mention,
            NotifyKind::Other => self.other,
        }
    }
}

/// How this computer notifies, on top of what Slack's preferences allow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotifyChoices {
    /// Replies in threads you follow notify.
    pub thread_replies: bool,
    /// A notification says the message's text.
    pub show_text: bool,
    pub sounds: SoundChoices,
    /// A message in the conversation or thread on screen plays its sound, with no notification.
    pub focused_sound: bool,
    /// On Windows, a notification flashes the taskbar button while the window is away.
    pub flash_taskbar: bool,
}

impl Default for NotifyChoices {
    fn default() -> Self {
        NotifyChoices {
            thread_replies: true,
            show_text: true,
            sounds: SoundChoices::default(),
            focused_sound: false,
            flash_taskbar: true,
        }
    }
}

impl NotifyChoices {
    /// The saved choices, each field on its own: a missing or bad one is the default.
    pub(crate) fn read(saved: Option<&Value>) -> Self {
        let d = NotifyChoices::default();
        let get = |k: &str| saved.and_then(|v| v.get(k));
        let sound = |k: &str| {
            let v = get("sounds").and_then(|s| s.get(k)).cloned();
            v.and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default()
        };
        NotifyChoices {
            thread_replies: get("thread_replies")
                .and_then(Value::as_bool)
                .unwrap_or(d.thread_replies),
            show_text: get("show_text")
                .and_then(Value::as_bool)
                .unwrap_or(d.show_text),
            sounds: SoundChoices {
                direct: sound("direct"),
                mention: sound("mention"),
                other: sound("other"),
                vip: (get("sounds").and_then(|s| s.get("vip")).cloned())
                    .and_then(|v| serde_json::from_value(v).ok()),
            },
            focused_sound: get("focused_sound")
                .and_then(Value::as_bool)
                .unwrap_or(d.focused_sound),
            flash_taskbar: get("flash_taskbar")
                .and_then(Value::as_bool)
                .unwrap_or(d.flash_taskbar),
        }
    }
}

/// A sine that dies away, sliding from `hz.0` to `hz.1`. Times are in seconds.
struct Tone {
    at: f32,
    len: f32,
    hz: (f32, f32),
    gain: f32,
}

const fn tone(at: f32, len: f32, hz: (f32, f32), gain: f32) -> Tone {
    Tone { at, len, hz, gain }
}

const PING: &[Tone] = &[
    tone(0.0, 0.4, (1320.0, 1320.0), 1.0),
    tone(0.0, 0.25, (2640.0, 2640.0), 0.25),
];
const CHIME: &[Tone] = &[
    tone(0.0, 0.4, (880.0, 880.0), 1.0),
    tone(0.14, 0.42, (1175.0, 1175.0), 1.0),
];
const KNOCK: &[Tone] = &[
    tone(0.0, 0.12, (210.0, 150.0), 1.0),
    tone(0.16, 0.14, (210.0, 150.0), 0.9),
];
const POP: &[Tone] = &[tone(0.0, 0.1, (420.0, 900.0), 1.0)];

impl Sound {
    pub const ALL: [Sound; 6] = [
        Sound::System,
        Sound::None,
        Sound::Ping,
        Sound::Chime,
        Sound::Knock,
        Sound::Pop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sound::System => "System default",
            Sound::None => "None",
            Sound::Ping => "Ping",
            Sound::Chime => "Chime",
            Sound::Knock => "Knock",
            Sound::Pop => "Pop",
        }
    }

    fn tones(self) -> &'static [Tone] {
        match self {
            Sound::System | Sound::None => &[],
            Sound::Ping => PING,
            Sound::Chime => CHIME,
            Sound::Knock => KNOCK,
            Sound::Pop => POP,
        }
    }

    /// One the app plays itself.
    pub fn is_own(self) -> bool {
        !self.tones().is_empty()
    }

    /// The samples of one of our own sounds, at [`SOUND_RATE`]; empty for the others.
    pub fn samples(self) -> Vec<f32> {
        let rate = SOUND_RATE as f32;
        let frames = |seconds: f32| (seconds * rate) as usize;
        let tones = self.tones();
        let total = tones.iter().map(|t| frames(t.at) + frames(t.len)).max();
        let mut out = vec![0.0_f32; total.unwrap_or(0)];
        for tone in tones {
            let (start, len) = (frames(tone.at), frames(tone.len));
            let mut phase = 0.0_f32;
            for (i, sample) in out[start..start + len].iter_mut().enumerate() {
                let t = i as f32 / rate;
                // Rises and falls from silence, so neither end clicks.
                let attack = (t / 0.006).min(1.0);
                let release = ((len - 1 - i) as f32 / rate / 0.02).min(1.0);
                let decay = (-5.0 * t / tone.len).exp();
                *sample += tone.gain * attack * release * decay * phase.sin();
                let hz = tone.hz.0 + (tone.hz.1 - tone.hz.0) * t / tone.len;
                phase += std::f32::consts::TAU * hz / rate;
            }
        }
        let loudest = out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        if loudest > 0.0 {
            out.iter_mut().for_each(|s| *s *= PEAK / loudest);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_sounds_are_short_quiet_start_and_end_at_zero_and_differ() {
        let own: Vec<Sound> = Sound::ALL.into_iter().filter(|s| s.is_own()).collect();
        assert_eq!(own.len(), 4);
        let all: Vec<Vec<f32>> = own.iter().map(|s| s.samples()).collect();
        for (sound, samples) in own.iter().zip(&all) {
            assert!(samples.len() < SOUND_RATE as usize * 6 / 10, "{sound:?}");
            let ends = [samples[0], samples[samples.len() - 1]];
            assert!(ends.iter().all(|s| s.abs() < 0.01), "{sound:?}: {ends:?}");
            let loudest = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!(loudest > 0.2 && loudest < 0.5, "{sound:?}: {loudest}");
        }
        for (i, a) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|b| a != b));
        }
        assert!(Sound::System.samples().is_empty() && Sound::None.samples().is_empty());
    }
}
