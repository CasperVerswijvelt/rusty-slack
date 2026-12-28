//! Preferences > Messages > "Automatically play animations". Off, a picture in a message and a
//! GIF picker tile stand on their first frame and play while the pointer is on them; a custom
//! emoji stands still; the large view plays.

use super::State;
use rune::{El, Image, Tx};
use slack_core::MediaKey;

impl State {
    /// The picture of `key` in a message or a picker tile: moving, or on its first frame,
    /// decoded for a draw `pt` view points long (0: its own size).
    pub(super) fn message_image(&self, key: &MediaKey, pt: f32) -> Option<Image> {
        let moves = self.animations_play.get() || self.hovered_picture.as_ref() == Some(key);
        if moves {
            if let Some(w) = self.workspaces.get(self.active) {
                w.media.in_message(key);
            }
            self.image_sized(key, pt)
        } else {
            self.still_sized(key, pt)
        }
    }

    /// `e` plays `key` while the pointer is on it.
    pub(super) fn plays_on_hover(&self, e: El, key: &MediaKey) -> El {
        if self.animations_play.get() {
            return e;
        }
        let key = key.clone();
        e.on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
            if inside {
                s.hovered_picture = Some(key.clone());
            } else if s.hovered_picture.as_ref() == Some(&key) {
                s.hovered_picture = None;
            }
        })
    }

    /// Preferences: saved, and applied at once.
    pub(super) fn set_play_animations(&mut self, play: bool) {
        self.change_settings(|s| s.play_animations = Some(play));
        self.animations_play.set(play);
        self.hovered_picture = None;
        self.apply_animations();
    }

    /// Takes what the view draws by to every workspace's pictures: after the choice, or Reduce
    /// Motion, moved.
    pub(super) fn apply_animations(&self) {
        let play = self.animations_play.get();
        if self.animations_applied.replace(play) == play {
            return;
        }
        self.media.set_playing(play);
        self.idle.media.set_playing(play);
        for w in &self.workspaces {
            w.media.set_playing(play);
        }
    }

    /// Whether the full and the first-frame decode held of `key` are animated. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_variants(&self, key: &MediaKey) -> (Option<bool>, Option<bool>) {
        self.media.variants_of(key)
    }

    /// Whether what a message draws of `key` moves; `None` while it decodes. For tests.
    #[cfg(feature = "test-support")]
    pub fn message_picture_moves(&self, key: &MediaKey) -> Option<bool> {
        Some(self.message_image(key, 0.0)?.is_animated())
    }
}
