//! The still first frame of each video recording on screen: a player that never plays.

use super::super::State;
use super::ClipPlayer;
use rune::{Player, PlayerState, Waker};
use slack_core::ClipKind;
use std::collections::HashMap;
use std::sync::Arc;

enum Poster {
    Ready(Box<dyn ClipPlayer>),
    /// There is no file to show.
    NoFile,
    /// Kept until the recording goes, so no player is made for it again.
    CantPlay,
}

#[derive(Default)]
pub(super) struct Posters(HashMap<String, Poster>);

impl Posters {
    pub(super) fn cant_play(&mut self, id: &str) {
        self.0.insert(id.to_string(), Poster::CantPlay);
    }
}

impl State {
    /// Keeps a poster for each recording of `shown` and no other. True when one came or went.
    pub(in crate::ui) fn show_posters(&mut self, shown: &[String]) -> bool {
        let posters = &mut self.clips.posters.0;
        let before = posters.len();
        posters.retain(|id, p| matches!(p, Poster::CantPlay) || shown.contains(id));
        let mut changed = posters.len() != before;
        for id in shown {
            let next = match self.clips.posters.0.get(id) {
                None => self.make_poster(id),
                Some(Poster::Ready(p)) if matches!(p.state(), PlayerState::Failed(_)) => {
                    Poster::CantPlay
                }
                Some(_) => continue,
            };
            self.clips.posters.0.insert(id.clone(), next);
            changed = true;
        }
        changed
    }

    fn make_poster(&self, id: &str) -> Poster {
        let Some(path) = self.recording_file(id).filter(|p| p.is_file()) else {
            return Poster::NoFile;
        };
        let player = (self.clips.players)(&path, ClipKind::Video);
        let waker: Waker = Arc::new(self.wake());
        player.set_waker(waker);
        Poster::Ready(player)
    }

    /// Recording `id` is about to be deleted.
    pub(in crate::ui) fn drop_poster(&mut self, id: &str) {
        self.clips.posters.0.remove(id);
    }

    /// What the preview of recording `id` draws while it does not play.
    pub(in crate::ui) fn recording_poster(&self, id: &str) -> Option<Player> {
        match self.clips.posters.0.get(id)? {
            Poster::Ready(p) => p.handle(),
            _ => None,
        }
    }

    /// The preview of recording `id` has nothing to press Play on.
    pub(in crate::ui) fn recording_has_no_file(&self, id: &str) -> bool {
        matches!(self.clips.posters.0.get(id), Some(Poster::NoFile))
    }

    pub(in crate::ui) fn recording_cant_play(&self, id: &str) -> bool {
        matches!(self.clips.posters.0.get(id), Some(Poster::CantPlay))
    }
}
