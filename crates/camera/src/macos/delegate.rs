//! The one object AVFoundation and the notification center call back.

use super::checks::{self, FinishError};
use super::{PixelHandle, Slot, lock, on_queue};
use crate::{Events, Frame, FrameSink};
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AnyThread, DefinedClass, Message, define_class, msg_send};
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureFileOutput,
    AVCaptureFileOutputRecordingDelegate, AVCaptureOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVError, AVErrorRecordingSuccessfullyFinishedKey,
    AVFoundationErrorDomain,
};
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::{
    NSArray, NSError, NSNotification, NSNumber, NSObjectProtocol, NSString, NSURL,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub(super) struct Ivars {
    pub events: Events,
    /// `Backend::finish` was called.
    pub asked: Arc<AtomicBool>,
    pub sink: Mutex<FrameSink>,
    /// Unique ids of the camera and the microphone.
    pub devices: [String; 2],
    /// Holds the capture, which holds this object: neither goes while AVFoundation can still
    /// call. Emptied once the session is stopped and the file is closed.
    pub slot: Arc<Slot>,
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Ivars]
    pub(super) struct Delegate;

    // Selectors for `addObserver:selector:name:object:`. Posted on any thread.
    impl Delegate {
        #[unsafe(method(sessionEnded:))]
        fn session_ended(&self, _: &NSNotification) {
            self.ivars().events.interrupted();
        }

        #[unsafe(method(deviceGone:))]
        fn device_gone(&self, notification: &NSNotification) {
            let device = notification
                .object()
                .and_then(|o| o.downcast::<AVCaptureDevice>().ok());
            // SAFETY: a read-only property of a live device.
            let id = device.map(|d| unsafe { d.uniqueID() }.to_string());
            if id.is_some_and(|id| self.ivars().devices.contains(&id)) {
                self.ivars().events.interrupted();
            }
        }
    }

    // SAFETY: NSObject implements it.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the required method is there and the signatures are the header's. It promises no
    // thread, and the ivars are Sync.
    unsafe impl AVCaptureFileOutputRecordingDelegate for Delegate {
        #[unsafe(method(captureOutput:didStartRecordingToOutputFileAtURL:fromConnections:))]
        fn did_start(
            &self,
            _: &AVCaptureFileOutput,
            _: &NSURL,
            _: &NSArray<AVCaptureConnection>,
        ) {
            self.ivars().events.started();
        }

        #[unsafe(method(captureOutput:didFinishRecordingToOutputFileAtURL:fromConnections:error:))]
        fn did_finish(
            &self,
            output: &AVCaptureFileOutput,
            _: &NSURL,
            _: &NSArray<AVCaptureConnection>,
            error: Option<&NSError>,
        ) {
            let ivars = self.ivars();
            // The queue may let go of this object before the call returns.
            let _ = Retained::autorelease_ptr(self.retain());
            // SAFETY: a read-only property of a live output, and arithmetic.
            let duration = unsafe { output.recordedDuration().seconds() };
            let asked = ivars.asked.load(Ordering::SeqCst);
            let (reason, result) = checks::ending(asked, error.map(finish_error));
            ivars.events.finished(reason, duration, result);
            let slot = ivars.slot.clone();
            on_queue(ivars.events.clone(), move || super::file_closed(&slot));
        }
    }

    // SAFETY: the signature is the header's. Called on the queue given to the output.
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Delegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(
            &self,
            _: &AVCaptureOutput,
            sample: &CMSampleBuffer,
            _: &AVCaptureConnection,
        ) {
            // SAFETY: the buffer is live during the call, and the result is retained.
            if let Some(image) = unsafe { sample.image_buffer() } {
                lock(&self.ivars().sink)(Frame::Pixels(PixelHandle(image)));
            }
        }
    }
);

impl Delegate {
    pub(super) fn new(ivars: Ivars) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ivars);
        // SAFETY: `init` is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

fn finish_error(error: &NSError) -> FinishError {
    // SAFETY: constants of the framework.
    let (av, key) = unsafe {
        (
            AVFoundationErrorDomain,
            AVErrorRecordingSuccessfullyFinishedKey,
        )
    };
    read_finish_error(error, av, key)
}

fn read_finish_error(
    error: &NSError,
    av: Option<&NSString>,
    playable: Option<&NSString>,
) -> FinishError {
    let (domain, code) = (error.domain(), error.code());
    let limit = av.is_some_and(|av| *av == *domain) && code == AVError::MaximumDurationReached.0;
    let info = error.userInfo();
    let playable = playable
        .and_then(|key| info.objectForKey(key))
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .map(|value| value.as_bool());
    FinishError {
        limit,
        playable,
        detail: format!("{domain} {code}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::runtime::AnyObject;
    use objc2::{ClassType, sel};
    use objc2_foundation::NSDictionary;

    /// Foundation objects only.
    fn read(domain: &str, code: isize, playable: Option<&AnyObject>) -> FinishError {
        let (av, key) = (NSString::from_str("av"), NSString::from_str("playable"));
        let info = playable.map(|value| NSDictionary::from_slices(&[&*key], &[value]));
        // SAFETY: the value is an NSNumber or an NSString, both valid in an error's info.
        let error = unsafe {
            NSError::errorWithDomain_code_userInfo(
                &NSString::from_str(domain),
                code,
                info.as_deref(),
            )
        };
        read_finish_error(&error, Some(&av), Some(&key))
    }

    /// Registering the class checks its methods against the system's protocols (debug builds).
    /// It creates no object and calls nothing of AVFoundation.
    #[test]
    fn the_delegate_fits_its_protocols_and_answers_the_notifications() {
        let class = Delegate::class();
        for selector in [sel!(sessionEnded:), sel!(deviceGone:)] {
            assert!(class.instance_method(selector).is_some());
        }
    }

    #[test]
    fn a_finish_error_is_read_from_its_successfully_finished_key() {
        let (yes, no) = (NSNumber::new_bool(true), NSNumber::new_bool(false));
        assert_eq!(read("av", -1, Some(&yes)).playable, Some(true));
        assert_eq!(read("av", -1, Some(&no)).playable, Some(false));
        assert_eq!(read("av", -1, None).playable, None);
        let odd = NSString::from_str("yes");
        assert_eq!(read("av", -1, Some(&odd)).playable, None);
    }

    #[test]
    fn the_time_limit_is_told_by_domain_and_code() {
        let error = read("av", -11810, None);
        assert!(error.limit);
        assert_eq!(error.detail, "av -11810");
        assert!(!read("other", -11810, None).limit);
        assert!(!read("av", -11807, None).limit);
    }
}
