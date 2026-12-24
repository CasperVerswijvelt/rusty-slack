//! The camera through AVFoundation. Built from the SDK headers, not yet run on a device.
//!
//! Every session call runs on one serial queue for the whole process, so a capture's shutdown is
//! over before the next one opens, and `startRunning` blocks nobody.

mod checks;
mod delegate;
mod take;

use crate::{Backend, CameraError, Events, FinishReason, FrameSink, Limits};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use take::Take;

/// A retained `CVPixelBuffer`, released on drop.
pub struct PixelHandle(CFRetained<CVPixelBuffer>);

// SAFETY: Core Foundation retains and releases atomically, and the handle only gives the pointer
// out: nothing here reads or writes the pixels.
unsafe impl Send for PixelHandle {}

impl PixelHandle {
    /// The `CVPixelBufferRef`, valid as long as the handle. Retain it to keep it longer.
    pub fn as_ptr(&self) -> *mut c_void {
        CFRetained::as_ptr(&self.0).as_ptr().cast()
    }
}

/// The capture, while the session runs or the file is open. Only locked on the session queue.
type Slot = Mutex<Option<Take>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `work` on the session queue. An Objective-C exception or a panic in it ends the capture
/// instead of the app.
fn on_queue(events: Events, work: impl FnOnce() + Send + 'static) {
    static QUEUE: OnceLock<DispatchRetained<DispatchQueue>> = OnceLock::new();
    // No attribute means serial.
    let queue = QUEUE.get_or_init(|| DispatchQueue::new("rusty-slack.camera.session", None));
    queue.exec_async(move || {
        let run = || objc2::exception::catch(AssertUnwindSafe(work));
        let trouble = match catch_unwind(AssertUnwindSafe(|| autoreleasepool(|_| run()))) {
            Ok(Ok(())) => return,
            Ok(Err(_)) => "AVFoundation threw an exception",
            Err(_) => "the camera code panicked",
        };
        let failed = || events.failed(CameraError::Start(trouble.into()));
        let _ = catch_unwind(AssertUnwindSafe(failed));
    });
}

/// `didFinishRecording` came. On the session queue.
fn file_closed(slot: &Slot) {
    release(slot, |take| take.recording = false);
}

/// Lets go of the capture when the session is stopped and no file is open.
fn release(slot: &Slot, change: impl FnOnce(&mut Take)) {
    let over = {
        let mut slot = lock(slot);
        if let Some(take) = slot.as_mut() {
            change(take);
        }
        slot.take_if(|take| take.stopped && !take.recording)
    };
    drop(over);
}

struct Live {
    events: Events,
    asked: Arc<AtomicBool>,
    slot: Arc<Slot>,
}

#[derive(Default)]
pub(crate) struct MacBackend(Option<Live>);

impl Backend for MacBackend {
    fn open(&mut self, path: &Path, limits: Limits, sink: FrameSink, events: Events) {
        let live = self.0.insert(Live {
            events: events.clone(),
            asked: Arc::default(),
            slot: Arc::default(),
        });
        let (asked, slot, path) = (live.asked.clone(), live.slot.clone(), path.to_path_buf());
        on_queue(events.clone(), move || {
            if let Err(error) = take::open(&slot, &path, limits, sink, events.clone(), &asked) {
                events.failed(error);
            }
        });
    }

    fn finish(&mut self) {
        let Some(live) = &self.0 else { return };
        // Seen by an `open` that is still running, which then starts no file.
        live.asked.store(true, Ordering::SeqCst);
        let (events, slot) = (live.events.clone(), live.slot.clone());
        on_queue(events.clone(), move || {
            let closing = lock(&slot).as_ref().is_some_and(Take::stop_recording);
            if !closing {
                let error = CameraError::Start("stopped before it recorded".into());
                events.finished(FinishReason::Asked, 0.0, Err(error));
            }
        });
    }

    fn shutdown(&mut self) {
        if let Some(Live { events, slot, .. }) = self.0.take() {
            on_queue(events, move || release(&slot, Take::stop_session));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_video::{CVPixelBufferCreate, kCVPixelFormatType_32BGRA};
    use std::ptr::NonNull;

    #[test]
    fn a_pixel_handle_holds_its_buffer_until_dropped() {
        let mut raw = std::ptr::null_mut();
        // SAFETY: plain memory from Core Video, and a valid place for the result.
        unsafe {
            CVPixelBufferCreate(
                None,
                4,
                4,
                kCVPixelFormatType_32BGRA,
                None,
                NonNull::from(&mut raw),
            )
        };
        // SAFETY: created just above with one reference, which this takes over.
        let buffer = unsafe { CFRetained::from_raw(NonNull::new(raw).unwrap()) };
        let handle = PixelHandle(buffer.clone());
        assert_eq!(handle.as_ptr(), raw.cast());
        assert_eq!(buffer.retain_count(), 2);
        std::thread::spawn(move || drop(handle)).join().unwrap();
        assert_eq!(buffer.retain_count(), 1);
    }

    #[test]
    fn a_throw_or_a_panic_on_the_queue_does_not_stop_it() {
        let (events, ended) = crate::session::test_events();
        on_queue(events.clone(), || {
            let object = objc2_foundation::NSObject::new();
            // SAFETY: any object can be thrown.
            objc2::exception::throw(unsafe { objc2::rc::Retained::cast_unchecked(object) })
        });
        assert!(ended());
        on_queue(events.clone(), || panic!("on purpose"));
        let (tx, rx) = std::sync::mpsc::channel();
        on_queue(events, move || tx.send(()).unwrap());
        rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    }
}
