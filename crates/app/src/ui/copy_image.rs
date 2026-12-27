//! "Copy image": the original is loaded through the media path (the disk cache first), decoded off
//! the UI thread and put on the clipboard. Nothing waits for it, and it does not care what is on
//! screen by then.

use super::{State, keys};
use rune::{CopyImageError, Image, ImageLimits, KeyEvent, Tx};
use slack_core::{
    Command, CopyImage, IMAGE_COPIED, IMAGE_COPY_FAILED, IMAGE_TOO_BIG, MediaKey, MediaState,
};

/// The picture on its way to the clipboard.
pub(super) struct Copying {
    /// The workspace it was asked in: its core has the bytes.
    team: String,
    key: MediaKey,
    /// The decode, once the bytes are in.
    img: Option<Image>,
}

impl State {
    /// Starts a copy of `copy`, over any still loading.
    pub(super) fn copy_image(&mut self, copy: CopyImage, tx: &mut Tx) {
        self.copying = None;
        if copy.too_big {
            return self.copy_toast(IMAGE_TOO_BIG);
        }
        let key = copy.key;
        if self.ws().is_some_and(|w| w.core.media(&key).is_none()) {
            self.command(Command::LoadMedia(key.clone()));
        }
        self.copying = Some(Copying {
            team: self.view.team_id.clone(),
            key,
            img: None,
        });
        self.poll_copy(tx);
    }

    /// Puts `text` on the clipboard: a picture still loading must not overwrite it later.
    pub(super) fn copy_text(&mut self, text: impl Into<String>, tx: &mut Tx) {
        self.copying = None;
        tx.copy(text.into());
    }

    /// Cmd+C and Cmd+X in a text field write the clipboard without passing [`Self::copy_text`].
    pub(super) fn note_copy_key(&mut self, ev: &KeyEvent) {
        if keys::writes_clipboard(ev) {
            self.copying = None;
        }
    }

    fn copy_toast(&mut self, text: &str) {
        self.command(Command::ShowToast { text: text.into() });
    }

    /// Takes the next step of the copy in hand: called every frame.
    pub(super) fn poll_copy(&mut self, tx: &mut Tx) {
        let Some(mut c) = self.copying.take() else {
            return;
        };
        let Some(w) = self.workspaces.iter().find(|w| w.view.team_id == c.team) else {
            // Signed out of it: nothing to say.
            return;
        };
        let img = match c.img.take() {
            Some(img) => img,
            None => match w.core.media(&c.key) {
                Some(MediaState::Loading) => {
                    self.copying = Some(c);
                    return;
                }
                Some(MediaState::Ready(bytes)) => {
                    // A GIF gives its first frame.
                    let limits = ImageLimits::new().with_first_frame_only(true);
                    let img = (self.image_cache.borrow().as_ref())
                        .map(|cache| cache.load_with_limits(bytes, limits));
                    let Some(img) = img else {
                        return self.copy_toast(IMAGE_COPY_FAILED);
                    };
                    img.warm();
                    img
                }
                Some(MediaState::Failed) | None => return self.copy_toast(IMAGE_COPY_FAILED),
            },
        };
        if img.error().is_some() {
            self.copy_toast(IMAGE_COPY_FAILED);
        } else if !img.is_ready() {
            c.img = Some(img);
            self.copying = Some(c);
        } else {
            tx.copy_image_then(&img, |s: &mut State, done, _| match done {
                Ok(()) => s.copy_toast(IMAGE_COPIED),
                Err(CopyImageError::TooLarge) => s.copy_toast(IMAGE_TOO_BIG),
                // A newer copy took the clipboard.
                Err(CopyImageError::Superseded) => {}
                Err(_) => s.copy_toast(IMAGE_COPY_FAILED),
            });
        }
    }
}
