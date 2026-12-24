//! The live picture of the camera, from its thread to the window.

use super::State;
use rune::native_surface::{ByteFrame, ColorInfo, Format};
use rune::{AppHandle, NativeSurface};
use slack_camera::{Frame, FrameSink};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Holds the newest frame only: one that is not drawn in time is replaced. It stays when no more
/// come, until every clone of the surface is gone or [`Picture::clear`].
pub(super) struct Picture {
    surface: NativeSurface,
    cleared: Arc<AtomicBool>,
}

impl Picture {
    /// A frame wakes `app` for the poll, which moves nothing: the window is painted again
    /// without building or laying out its views.
    pub(super) fn new(app: Option<AppHandle<State>>) -> Self {
        let surface = NativeSurface::new();
        surface.set_mirrored(true);
        if let Some(app) = app {
            surface.set_waker(Arc::new(move || app.wake()));
        }
        Picture {
            surface,
            cleared: Arc::default(),
        }
    }

    pub(super) fn surface(&self) -> &NativeSurface {
        &self.surface
    }

    /// Takes frames on the camera's thread, without waiting for a draw. One that cannot be shown
    /// is dropped.
    pub(super) fn sink(&self) -> FrameSink {
        let (surface, cleared) = (self.surface.clone(), self.cleared.clone());
        let mut n = 0;
        Box::new(move |frame| {
            n += 1;
            let _ = push(&surface, frame, n);
            // After the push, so that a clear meanwhile wins.
            if cleared.load(Ordering::SeqCst) {
                surface.clear();
            }
        })
    }

    /// Lets the last frame go, and any that still comes.
    pub(super) fn clear(&self) {
        self.cleared.store(true, Ordering::SeqCst);
        self.surface.clear();
    }
}

fn push(surface: &NativeSurface, frame: Frame, n: u64) -> Result<(), String> {
    match frame {
        Frame::Bgra { w, h, data } => {
            let planes = [data, Vec::new()];
            let color = ColorInfo::default();
            surface.push_bytes(ByteFrame::new(w, h, Format::Bgra, color, planes), n)
        }
        #[cfg(target_os = "macos")]
        Frame::Pixels(pixels) => {
            use rune::native_surface::macos::PixelBuffer;
            // SAFETY: `pixels` holds a live CVPixelBuffer during the call, and Rune retains its
            // own. The camera hands a buffer out when it is written, and its pool reuses it only
            // once nobody retains it. Nothing in this app writes to one or to its attachments.
            let buffer = unsafe { PixelBuffer::from_raw(pixels.as_ptr()) }?;
            surface.push(buffer, n)
        }
    }
}

/// Whether `surface` held a frame: only then does a clear change what it shows.
#[cfg(test)]
pub(super) fn holds(surface: &NativeSurface) -> bool {
    let before = surface.revision();
    surface.clear();
    surface.revision() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_the_last_frame_until_cleared_and_none_after() {
        let frame = || Frame::Bgra {
            w: 2,
            h: 2,
            data: vec![0; 16],
        };
        let picture = Picture::new(None);
        assert!(picture.surface.is_mirrored());
        let mut sink = picture.sink();
        sink(frame());
        assert!(holds(&picture.surface));
        sink(frame());
        picture.clear();
        assert!(!holds(&picture.surface));
        sink(frame());
        assert!(!holds(&picture.surface), "a late frame");
    }
}
