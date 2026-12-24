//! One capture's AVFoundation objects.
//!
//! AVFoundation throws on misuse, so each call that can throw is asked about first.

use super::checks;
use super::delegate::{Delegate, Ivars};
use super::{Slot, lock};
use crate::{CameraError, Events, FrameSink, Limits};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::sel;
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVCaptureDeviceInput,
    AVCaptureDeviceWasDisconnectedNotification, AVCaptureMovieFileOutput, AVCaptureSession,
    AVCaptureSessionDidStopRunningNotification, AVCaptureSessionPreset1280x720,
    AVCaptureSessionRuntimeErrorNotification, AVCaptureSessionWasInterruptedNotification,
    AVCaptureVideoDataOutput, AVFileTypeQuickTimeMovie, AVMediaType, AVMediaTypeAudio,
    AVMediaTypeVideo, AVVideoCodecKey, AVVideoCodecTypeH264,
};
use objc2_core_foundation::CFString;
use objc2_core_media::CMTime;
use objc2_core_video::{
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{
    NSBundle, NSDictionary, NSError, NSNotificationCenter, NSNumber, NSString, NSURL,
};
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A killed app leaves a file that plays up to the last fragment.
const FRAGMENT_SECONDS: f64 = 5.0;

pub(super) struct Take {
    session: Retained<AVCaptureSession>,
    movie: Retained<AVCaptureMovieFileOutput>,
    preview: Retained<AVCaptureVideoDataOutput>,
    delegate: Retained<Delegate>,
    /// Frames arrive here, one at a time.
    frames: DispatchRetained<DispatchQueue>,
    /// A file was asked for and `didFinishRecording` has not come yet.
    pub recording: bool,
    pub stopped: bool,
}

// SAFETY: after `open` stored it, a take is only used and dropped by work on the serial session
// queue, so never by two threads at once. None of these classes is tied to a thread.
unsafe impl Send for Take {}

fn start_error(why: &str) -> CameraError {
    CameraError::Start(why.into())
}

fn system_error(error: &NSError) -> CameraError {
    CameraError::Start(format!("{} {}", error.domain(), error.code()))
}

/// Sets the capture up in `slot` and asks for the file. After an error the slot can hold a running
/// session, which `shutdown` stops. When `asked` turns true no file is started.
pub(super) fn open(
    slot: &Arc<Slot>,
    path: &Path,
    limits: Limits,
    sink: FrameSink,
    events: Events,
    asked: &Arc<AtomicBool>,
) -> Result<(), CameraError> {
    // SAFETY: constants of the framework.
    let (video, audio) = unsafe { (AVMediaTypeVideo, AVMediaTypeAudio) };
    let (Some(video), Some(audio)) = (video, audio) else {
        return Err(start_error("no media types"));
    };
    let (camera, microphone) = checks::preflight(
        ["NSCameraUsageDescription", "NSMicrophoneUsageDescription"].map(usage_text),
        || allowed(video) && allowed(audio),
        || (device(video), device(audio)),
    )?;
    // SAFETY: a read-only property of a live device.
    let ids = [&camera, &microphone].map(|d| unsafe { d.uniqueID() }.to_string());
    let delegate = Delegate::new(Ivars {
        events,
        asked: asked.clone(),
        sink: Mutex::new(sink),
        devices: ids,
        slot: slot.clone(),
    });
    // Held through `startRunning`. Only work on this queue takes the lock.
    let mut slot = lock(slot);
    let take = slot.insert(Take::new(delegate));
    take.observe();
    take.connect(&[camera, microphone])?;
    take.configure(video, limits)?;
    if asked.load(Ordering::SeqCst) {
        return Ok(());
    }
    // SAFETY: not inside a configuration, which is what would throw. Blocks this queue only.
    unsafe { take.session.startRunning() };
    if asked.load(Ordering::SeqCst) {
        return Ok(());
    }
    take.record(path, [video, audio])
}

fn usage_text(key: &str) -> Option<String> {
    let value = NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(key))?;
    Some(value.downcast::<NSString>().ok()?.to_string())
}

/// Never asks the user.
fn allowed(media: &AVMediaType) -> bool {
    // SAFETY: `media` is video or audio. Others throw.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) };
    status == AVAuthorizationStatus::Authorized
}

fn device(media: &AVMediaType) -> Option<Retained<AVCaptureDevice>> {
    // SAFETY: a lookup with a valid media type.
    unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media) }
}

/// Toll-free bridged.
fn bridged(key: &'static CFString) -> &'static NSString {
    // SAFETY: every CFString is an NSString, and this one lives as long as the process.
    unsafe { &*std::ptr::from_ref(key).cast::<NSString>() }
}

impl Take {
    fn new(delegate: Retained<Delegate>) -> Self {
        // SAFETY: plain initializers, usable on any thread.
        let (session, movie, preview) = unsafe {
            (
                AVCaptureSession::new(),
                AVCaptureMovieFileOutput::new(),
                AVCaptureVideoDataOutput::new(),
            )
        };
        Self {
            session,
            movie,
            preview,
            delegate,
            frames: DispatchQueue::new("rusty-slack.camera.frames", None),
            recording: false,
            stopped: false,
        }
    }

    /// Everything that ends a take from outside.
    fn observe(&self) {
        let center = NSNotificationCenter::defaultCenter();
        let session: &AnyObject = &self.session;
        // SAFETY: the selectors exist on the delegate and take one notification, the objects are
        // of the documented types, and `drop` removes the observer while the delegate is alive.
        unsafe {
            for name in [
                AVCaptureSessionRuntimeErrorNotification,
                AVCaptureSessionWasInterruptedNotification,
                // The system can stop it by itself, such as for sleep.
                AVCaptureSessionDidStopRunningNotification,
            ] {
                center.addObserver_selector_name_object(
                    &self.delegate,
                    sel!(sessionEnded:),
                    Some(name),
                    Some(session),
                );
            }
            // Any device: that the notification has our very object is not documented.
            center.addObserver_selector_name_object(
                &self.delegate,
                sel!(deviceGone:),
                Some(AVCaptureDeviceWasDisconnectedNotification),
                None,
            );
        }
    }

    fn connect(&self, devices: &[Retained<AVCaptureDevice>]) -> Result<(), CameraError> {
        for device in devices {
            // SAFETY: a live device. `addInput` throws unless `canAddInput` agreed.
            unsafe {
                let input = AVCaptureDeviceInput::deviceInputWithDevice_error(device)
                    .map_err(|e| system_error(&e))?;
                if !self.session.canAddInput(&input) {
                    return Err(start_error("input refused"));
                }
                self.session.addInput(&input);
            }
        }
        // SAFETY: `addOutput` throws unless `canAddOutput` agreed.
        unsafe {
            if !self.session.canAddOutput(&self.movie) {
                return Err(start_error("file output refused"));
            }
            self.session.addOutput(&self.movie);
            if !self.session.canAddOutput(&self.preview) {
                return Err(start_error("preview output refused"));
            }
            self.session.addOutput(&self.preview);
        }
        Ok(())
    }

    /// After `connect`: what the session and the outputs offer depends on what is connected, and
    /// the codecs and pixel formats also on the preset.
    fn configure(&self, video: &AVMediaType, limits: Limits) -> Result<(), CameraError> {
        // SAFETY: the preset is only set when offered, else the default stays, which is High.
        unsafe {
            if self
                .session
                .canSetSessionPreset(AVCaptureSessionPreset1280x720)
            {
                self.session
                    .setSessionPreset(AVCaptureSessionPreset1280x720);
            }
        }
        // SAFETY: plain properties that take any value.
        unsafe {
            self.movie
                .setMaxRecordedDuration(CMTime::with_seconds(limits.max_seconds, 600));
            self.movie
                .setMovieFragmentInterval(CMTime::with_seconds(FRAGMENT_SECONDS, 600));
            let free = i64::try_from(limits.min_free_bytes).unwrap_or(i64::MAX);
            self.movie.setMinFreeDiskSpaceLimit(free);
        }
        self.use_h264(video)?;
        self.set_preview_format();
        // SAFETY: the queue is serial and not null, which is what would throw. The delegate
        // outlives the output's calls: see `drop`.
        unsafe {
            self.preview.setAlwaysDiscardsLateVideoFrames(true);
            self.preview.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*self.delegate)),
                Some(&self.frames),
            );
        }
        Ok(())
    }

    /// The movie output's own `availableVideoCodecTypes` does not exist on macOS. The header says
    /// the preview output's list for a QuickTime file is the same one.
    fn use_h264(&self, video: &AVMediaType) -> Result<(), CameraError> {
        // SAFETY: constants, a list, and a settings dictionary of the documented key and an
        // offered value, for a connection of this very output.
        unsafe {
            let connection = self
                .movie
                .connectionWithMediaType(video)
                .ok_or_else(|| start_error("no video connection"))?;
            let (Some(key), Some(h264), Some(mov)) = (
                AVVideoCodecKey,
                AVVideoCodecTypeH264,
                AVFileTypeQuickTimeMovie,
            ) else {
                return Ok(());
            };
            let offered = self
                .preview
                .availableVideoCodecTypesForAssetWriterWithOutputFileType(mov);
            if offered.containsObject(h264) {
                let value: &AnyObject = h264;
                let settings = NSDictionary::from_slices(&[key], &[value]);
                self.movie
                    .setOutputSettings_forConnection(Some(&settings), &connection);
            }
        }
        Ok(())
    }

    /// BGRA that Metal can draw without a copy. When it is not offered the default format stays.
    fn set_preview_format(&self) {
        let bgra = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        // SAFETY: AVVideoSettings.h allows the CVPixelBuffer.h keys, each has a value of its
        // documented type, and the format is one the output lists.
        unsafe {
            let offered = self.preview.availableVideoCVPixelFormatTypes();
            if !offered.containsObject(&bgra) {
                return;
            }
            let surface = NSDictionary::<NSString, AnyObject>::new();
            let metal = NSNumber::new_bool(true);
            let keys = [
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferIOSurfacePropertiesKey,
                kCVPixelBufferMetalCompatibilityKey,
            ]
            .map(bridged);
            let values: [&AnyObject; 3] = [&bgra, &surface, &metal];
            self.preview
                .setVideoSettings(Some(&NSDictionary::from_slices(&keys, &values)));
        }
    }

    /// Starts the file, once the session really runs.
    fn record(&mut self, path: &Path, media: [&AVMediaType; 2]) -> Result<(), CameraError> {
        let url = NSURL::from_file_path(path).ok_or_else(|| start_error("bad path"))?;
        // SAFETY: a file URL, a running session and live connections, without which it throws.
        // The delegate stays alive until `didFinishRecording`: the slot keeps this take, and
        // the header promises that call for every recording asked for.
        unsafe {
            if !self.session.isRunning() {
                return Err(start_error("the session did not run"));
            }
            for media in media {
                let ready = self
                    .movie
                    .connectionWithMediaType(media)
                    .is_some_and(|c| c.isEnabled() && c.isActive());
                if !ready {
                    return Err(start_error("a connection is not active"));
                }
            }
            self.recording = true;
            let start = || {
                self.movie.startRecordingToOutputFileURL_recordingDelegate(
                    &url,
                    ProtocolObject::from_ref(&*self.delegate),
                );
            };
            // No file then, and no `didFinishRecording`.
            if objc2::exception::catch(AssertUnwindSafe(start)).is_err() {
                self.recording = false;
                return Err(start_error("the file could not be started"));
            }
        }
        Ok(())
    }

    /// False when there is no file to close.
    pub(super) fn stop_recording(&self) -> bool {
        if self.recording {
            // SAFETY: takes no argument and may be called at any time.
            unsafe { self.movie.stopRecording() };
        }
        self.recording
    }

    /// The light goes off. An open file is closed by AVFoundation.
    pub(super) fn stop_session(&mut self) {
        self.stopped = true;
        self.silence();
        // SAFETY: not inside a configuration, which is what would throw.
        unsafe { self.session.stopRunning() };
    }

    /// No more notifications or frames. A frame being delivered still ends.
    fn silence(&self) {
        // SAFETY: the delegate is the registered observer. A null queue is allowed with no delegate.
        unsafe {
            NSNotificationCenter::defaultCenter().removeObserver(&self.delegate);
            self.preview.setSampleBufferDelegate_queue(None, None);
        }
    }
}

impl Drop for Take {
    fn drop(&mut self) {
        self.silence();
        // The output is not known to retain its delegate, so it goes after the last frame.
        let delegate = self.delegate.clone();
        self.frames.exec_async(move || drop(delegate));
    }
}
