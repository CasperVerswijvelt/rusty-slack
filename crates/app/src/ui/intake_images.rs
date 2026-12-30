//! The decoded images the view draws, asked of core the first time.

use super::*;

impl State {
    /// The decoded image of `key` at its own size; asks core for it the first time.
    pub(super) fn image(&self, key: &MediaKey) -> Option<Image> {
        self.image_in(self.active, key, 0.0)
    }

    /// As [`State::image`], decoded for a draw `pt` view points square (see `Media`).
    pub(super) fn image_sized(&self, key: &MediaKey, pt: f32) -> Option<Image> {
        self.image_in(self.active, key, pt)
    }

    /// Called by every run of the view, before it sets its zoom: `env_scale` is the previous
    /// run's screen scale times its zoom, `zoom` the one this run sets.
    pub(super) fn track_scale(&self, env_scale: f32, zoom: f32) {
        let [last, _] = self.frame.px_scale.get();
        self.frame.px_scale.set([zoom, env_scale / last * zoom]);
    }

    /// The decoded image of `key` when it is already decoded; asks for nothing.
    pub(super) fn image_if_loaded(&self, key: &MediaKey) -> Option<Image> {
        let media = &self.workspaces.get(self.active)?.media;
        media.drawn_in(self.win_id()).loaded(key)
    }

    /// As [`State::image_sized`] for workspace `i`'s images, drawn or not (the rail's icons);
    /// `pt` 0 is the image's own size.
    pub(super) fn image_in(&self, i: usize, key: &MediaKey, pt: f32) -> Option<Image> {
        self.decoded_in(i, key, pt, false)
    }

    /// As [`State::image_sized`], the first frame alone.
    pub(super) fn still_sized(&self, key: &MediaKey, pt: f32) -> Option<Image> {
        self.decoded_in(self.active, key, pt, true)
    }

    fn decoded_in(&self, i: usize, key: &MediaKey, pt: f32, still: bool) -> Option<Image> {
        let w = self.workspaces.get(i)?;
        let px = if pt > 0.0 {
            (pt * self.frame.px_scale.get()[1]).ceil().max(1.0) as u32
        } else {
            0
        };
        w.media.drawn_in(self.win_id()).image(
            key,
            px,
            still,
            // Says it is drawn too: one still waiting to be fetched goes next.
            || w.core.media_drawn(key),
            || {
                w.core.send(Command::LoadMedia(key.clone()));
                if let Some(sent) = self.media_sent.borrow_mut().as_mut() {
                    sent.push(key.clone());
                }
            },
        )
    }

    /// Takes every free fetch slot of the active workspace until dropped. For tests.
    #[cfg(feature = "test-support")]
    pub fn hold_media_fetches(&self) -> Box<dyn std::any::Any + Send> {
        let w = self.ws().expect("a workspace");
        w.core.hold_media_fetches()
    }

    /// The keys waiting for a fetch slot, the next one first. For tests.
    #[cfg(feature = "test-support")]
    pub fn media_queue(&self) -> Vec<MediaKey> {
        self.ws().map_or_else(Vec::new, |w| w.core.media_queue())
    }

    /// Core says `key` failed and is not due a retry: its placeholder stays.
    pub(super) fn image_failed(&self, key: &MediaKey) -> bool {
        self.workspaces
            .get(self.active)
            .is_some_and(|w| w.core.media(key) == Some(MediaState::Failed))
    }

    /// `key` failed and has not loaded since, retry or not: its `:name:` stays.
    pub(super) fn image_has_failed(&self, key: &MediaKey) -> bool {
        self.media.has_failed(key)
    }

    /// The `LoadMedia` keys the UI sent, in order, since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn media_requests(&self) -> Vec<MediaKey> {
        self.media_sent.borrow().clone().unwrap_or_default()
    }

    /// Every key the UI asked core for has a decoded handle. For tests.
    #[cfg(feature = "test-support")]
    pub fn all_requested_images_decoded(&self) -> bool {
        self.media_requests()
            .iter()
            .all(|k| self.media.size_of(k).is_some())
    }

    /// The decoded size of `key`'s image; `None` while loading, failed or evicted. Asks for it.
    #[cfg(feature = "test-support")]
    pub fn image_size(&self, key: &MediaKey) -> Option<[u32; 2]> {
        self.image(key)?.size()
    }

    /// The decoded size `key`'s handle holds now; asks for nothing. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_held_size(&self, key: &MediaKey) -> Option<[u32; 2]> {
        self.media.size_of(key)
    }

    /// Core drops the encoded bytes of `key`. For tests.
    #[cfg(feature = "test-support")]
    pub fn forget_encoded(&self, key: &MediaKey) {
        if let Some(w) = self.ws() {
            w.core.forget_media(key);
        }
    }

    /// The active workspace's decoded bytes and handles. For benches.
    #[cfg(feature = "test-support")]
    pub fn held_images(&self) -> (usize, Vec<super::HeldImage>) {
        self.media.held_handles()
    }

    /// The encoded bytes core holds for `keys` in the active workspace. For benches.
    #[cfg(feature = "test-support")]
    pub fn encoded_held(&self, keys: &[MediaKey]) -> usize {
        let Some(w) = self.ws() else { return 0 };
        let len = |k| match w.core.media(k) {
            Some(MediaState::Ready(bytes)) => bytes.len(),
            _ => 0,
        };
        keys.iter().map(len).sum()
    }

    /// How many image handles are kept, and how many keys failed. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_counts(&self) -> (usize, usize) {
        (self.media.handles(), self.media.failed())
    }

    /// Changes the decoded-size budget handles are evicted over. For tests.
    #[cfg(feature = "test-support")]
    pub fn set_image_budget(&mut self, bytes: usize) {
        self.media.set_budget(bytes);
    }

    /// As [`State::image_size`] for workspace `team`'s images, drawn or not. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_size_in(&self, team: &str, key: &MediaKey) -> Option<[u32; 2]> {
        let i = self
            .workspaces
            .iter()
            .position(|w| w.view.team_id == team)?;
        self.image_in(i, key, 0.0)?.size()
    }
}
