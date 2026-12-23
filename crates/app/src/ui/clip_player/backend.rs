//! What plays a clip's file: Rune's player, or a test's fake.

use rune::{Player, PlayerState, Waker};
use slack_core::ClipKind;
use std::path::Path;

/// What the player needs of a platform player: [`Player`], or a test's fake.
pub trait ClipPlayer {
    fn play(&self);
    fn pause(&self);
    fn seek(&self, seconds: f64);
    fn set_rate(&self, rate: f32);
    fn set_muted(&self, muted: bool);
    fn state(&self) -> PlayerState;
    /// A video's moves only while an element draws it.
    fn time(&self) -> f64;
    fn duration(&self) -> Option<f64>;
    /// A video's size in px, once known.
    fn natural_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn set_waker(&self, _: Waker) {}
    /// What `El::video` draws.
    fn handle(&self) -> Option<Player> {
        None
    }
}

impl ClipPlayer for Player {
    fn play(&self) {
        Player::play(self);
    }
    fn pause(&self) {
        Player::pause(self);
    }
    fn seek(&self, seconds: f64) {
        Player::seek(self, seconds);
    }
    fn set_rate(&self, rate: f32) {
        Player::set_rate(self, rate);
    }
    fn set_muted(&self, muted: bool) {
        Player::set_muted(self, muted);
    }
    fn state(&self) -> PlayerState {
        Player::state(self)
    }
    fn time(&self) -> f64 {
        Player::time(self)
    }
    fn duration(&self) -> Option<f64> {
        Player::duration(self)
    }
    fn natural_size(&self) -> Option<(u32, u32)> {
        Player::natural_size(self)
    }
    fn set_waker(&self, waker: Waker) {
        Player::set_waker(self, waker);
    }
    fn handle(&self) -> Option<Player> {
        Some(self.clone())
    }
}

/// Makes the player of a clip's file.
pub type ClipPlayers = Box<dyn Fn(&Path, ClipKind) -> Box<dyn ClipPlayer>>;

pub(super) fn platform_player(path: &Path, kind: ClipKind) -> Box<dyn ClipPlayer> {
    Box::new(match kind {
        ClipKind::Video => Player::file(path),
        ClipKind::Audio => Player::audio(path.to_path_buf()),
    })
}
