# Record video clips (#106)

Voice recording is done. This is what is left: video. References below were checked against main after voice landed.

## State

- Voice is on main: core's `record` module (`crates/core/src/record.rs` and `record/`), `sync/recording.rs` (sending), `crates/app/src/ui/recorder.rs` and `recorder/{devices,kept,send}.rs`, `ui/record.rs` (the panel), `src/microphone.rs` (the only place that may call the real devices) and `crates/app/tests/record/`.
- Video today: the composer button and both "+" menu items exist, the video ones disabled with `record::VIDEO_HELP`. `RealDevices` answers `Restricted` for video.
- Look: the branch `record-mockup` (74e6905), read with `git show` only. Never merge or check it out.

Settled by Casper: recorder inside the message box as in the mockup; a recording is sent as an ordinary file, also on real accounts; unsent recordings stay on disk until sent or deleted, and a launch message names the conversation; switching channel stops and keeps.

## Rulings

These override anything below.

1. The spike cannot run now (nobody at the Mac). No agent opens a camera, raises a permission prompt or opens a window. The crate is built against documented AVFoundation behaviour, with the capture backend behind a trait so an `AVAssetWriter` backend can replace `AVCaptureMovieFileOutput`. The spike example and script are kept only if cheap; Casper runs them later.
2. Video buttons and menu items stay disabled on real accounts behind one constant, `record::VIDEO_CLIPS_AVAILABLE` (the pattern of `APP_ACTIONS_AVAILABLE` in `sync/interact.rs` and `SCHEDULING_AVAILABLE` in `sync/scheduled.rs`). In demo they work with the fake camera; `RUSTY_SLACK_DEMO_DEVICES=1` with demo in a real window uses the real devices. A stray click on a real account never reaches the camera: gated at the factory and at the action, not only the button.
3. The picture gate is gone. Build the proposed preview look; snap it in both themes afterwards; Casper judges later.
4. The live check steps go into `docs/live-testing.md` next to "Voice recording".
5. The crate `slack-camera` with objc2 AVFoundation bindings is accepted, versions pinned, a stub on Windows and Linux (only CI builds those).
6. A minimized, hidden or fully covered window stops and keeps, as voice does.

## Corrections from the plan review

These win over the text below. `[B2a]` names the task that builds each.

1. [B2a, B2b, B3a2] `interrupted` only records the reason and calls `finish` under the same deadline. The state stays `Finishing` until `finished` or the deadline, and only then becomes `Interrupted`. Test: interrupted, then finished later.
2. [B2a, B2b, B3a2] A successful finish nobody asked for is `Interrupted`, unless the error is `AVErrorMaximumDurationReached`, which is `Done`. `finished` carries that reason. Test both.
3. [B2a, B3a2] The shared state and the backend outlive `Camera` until `finished` or the deadline. Drop while recording means finish, then shutdown, and keep the file. After a cancel or an abandoned start a late finish still deletes the file. `on_quit` also waits (same total deadline) for cancelled captures. `restore` removes a recording media file with one of our ids and no sidecar file at all (never on another IO error). Test cancel, drop, then late finish.
4. [B2b] Objective-C exceptions abort the app: check `canAddInput`, `canAddOutput`, `canSetSessionPreset` (after adding inputs, fall back to High), and that a video connection exists before `startRecording`. Otherwise report `Start`. Set H.264 explicitly when the output offers it.
5. [B2b] All `MacBackend`s share one process-wide serial session queue, so an earlier shutdown completes before the next open.
6. [B2a, B3a1] `Camera::elapsed` counts from `started`, freezes at stop, and is replaced by the finished duration. `record_sync` calls `tick(clock)` before it reads a camera's state and sends no `Level` for video.
7. [B3a1] `video_enabled()` is a method over `self.demo` with a test support override, never a field computed in `State::new`. The source rule in `tests/ui_boundary.rs` also catches an imported or aliased `system`, with a sample for each. `MacBackend` is private.
8. [B4a] The poll creates one poster per visible ready video through `ClipPlayers`, so tests use the fake. Only file deletion, sign-out or the card going away drops it. Test that the frame stays while sending.
9. [B3b] Add `composer-video` to the openers of `follow_focus`. Test: Enter on the video button puts focus on `record-stop`.
10. [B3a2] `Failed` while `Finishing` sends `Finished { 0 }`, saves, then `SaveFailed`, as a voice stop that errors does. Test it.
11. [B3a1] `camera_errors_show_their_cards` lives in the app: pass each real `CameraError::to_string()` through `capture_event` and check the fault.
12. B3a is split. **B3a1**: core, the gate, `Devices::camera`, the fake camera, and the move to `capture.rs` with the voice tests unchanged. **B3a2**: video permissions, the asynchronous stop, cancel and quit, with `record/video.rs`. Both `Model: opus`.

## Not measured

Built from documentation, checked by nobody until the spike or the live check: memory; CPU; whether a killed process leaves a playable `.mov`; whether `maxRecordedDuration` and `minFreeDiskSpaceLimit` end the file cleanly; the queue the finish callback arrives on; whether `AVCaptureMovieFileOutput` and `AVCaptureVideoDataOutput` run together on one session; whether Rune's `Player` plays the file; whether the preview buffers are IOSurface backed as Rune needs; lips matching sound.

## Rune facts

Rune is pinned at rev f3cee29.

| Fact | What to do |
|---|---|
| `Tx::open_url` refuses `x-apple.systempreferences:` | `rune::privacy::open_system_settings(SystemSettingsPane::Camera)`, already mapped in `microphone.rs` |
| `rune::privacy::status(Permission::Camera)` never prompts; `request(Permission::Camera, cb)` may call back on a background queue and checks `NSCameraUsageDescription` first | map `PermissionStatus {NotDetermined, Granted, Denied, Restricted, Unsupported}` to `rune::MicPermission {Undetermined, Granted, Denied, Restricted}` (`Unsupported` is `Restricted`) |
| Only `microphone.rs` may name `privacy::` (`tests/ui_boundary.rs`, `REAL_MIC_CALLS`) | camera permission calls go there |
| The microphone's `stop` is synchronous and blocks up to 5 s; the app's `StopCapture` handler reads its result at once | the camera finishes later: `stop()` returns, the poll reads `Done`, and `on_quit` calls `wait_finished` |
| `rune::NativeSurface`: `new`, `push_bytes(ByteFrame, id)`, macOS `push(macos::PixelBuffer, id)`, `set_mirrored`, `set_waker`, `clear`; drawn by `El::native_surface(&s, SurfaceFit::Fill)` | preview mirrored, file not |
| `ByteFrame::new(w, h, Format::Bgra, ColorInfo, planes)` | the fake camera's frames |
| `rune::native_surface::macos::PixelBuffer` wraps `rune_objc`'s type, not `objc2-core-video`'s; `unsafe PixelBuffer::from_raw(ptr)` retains and needs IOSurface backing | one `unsafe` block in the app |
| `rune::Player::file(path)` is muted until told otherwise; a video that has not played shows a poster frame with no decoder held; headless creates no player and decodes the frame for `--snap` | the idle preview is "paused on the first frame" without playing |
| The CPU painter leaves a `NativeSurface` blank; `--snap` and `--script` use the GPU | do not judge the surface from `capture_subtree_pixels` |
| `on_quit_cleanup` is skipped on logout and shutdown | finish the file in `on_quit` |
| `on_visibility(false)` covers minimize, Cmd+H and a fully covered window | all stop and keep |
| Timers may run late while covered (App Nap) | the camera's own limits end the file |
| The headless clock moves with `Runtime::frame` | record tests set `rt.poll = Some(ui::poll)`; announcements read with `take_announcements` |

## Scope

In: macOS, camera video (`.mov`) in the channel and thread composers. Preview, delete, record again, send as an ordinary file. Refused, missing and failed states. Recordings survive quit.

Out: screen recording, pause and resume, device picker, effects, transcripts, trimming, separate recorder window, New message pane and edit box (buttons disabled), Windows and Linux recording, the official clip format (see Later).

## What exists, and what video adds

Core (`slack-core::record`):
- `RecordKind {Voice, Video}`, `Records::{begin(&target, kind, id), step(id, event) -> Vec<RecordEffect>, active, sign_out, restore, can_record(target, supported, restored), can_send, can_schedule}`, `RecordPhase {Asking, Recording, Finishing, Preview, Sending, Failed(String), Refused(Fault)}`, `Fault {Denied, Restricted, NoDevice, StartFailed (each with a kind), DiskFull}`, `MAX_RECORD_SECONDS = 300`.
- `view.rs`: `card(fault)` already words camera cards; `enough_space(kind, free)` (voice 50 MB, video 500 MB); `CaptureState {Idle, Starting, Recording, Paused, Stopped, Interrupted(String), Failed(String)}`, `capture_event(&state, kind, elapsed)`; private `fault_of(error, kind)` matches microphone texts only; `recorder_shown(view, target, ScreenFlags)`.
- `store.rs`: `.mov` is already in `MEDIA`; sidecar `Entry` holds `kind`; an empty levels list is fine.
- Sending needs nothing: `Command::SendRecording`, `clip_mime("mov")`, the name "Video clip ... .mov", tested by `a_recording_is_sent_under_a_plain_name_with_its_type`.
- Missing: the gate constant; a note for a video that stopped early (`INTERRUPTED_NOTE` names the microphone); the limit note when the camera ends itself at 300 s; public demo video bytes (`demo/clips.rs` has a private `VIDEO`).

App:
- `recorder/devices.rs`: `trait MicCapture {file_ext, start, stop -> Result<Recording, String>, cancel, state, elapsed, level, set_waker}`, `trait Devices {permission(kind), request(kind, done), open_settings(kind), mic(path), free_bytes(store)}`, `FakeDevices`.
- `recorder.rs` (776 lines, so new code goes in new files): `struct Capture {id, target, mic}` (Drop stops the mic), `State::{set_devices, record_pressed, start_recording, ask_permission, permission_answered, open_mic, record_event, save_recording, record_sync, check_capture, look_for_card, record_away, record_poll}`. `RecordKind::Voice` is hard coded in `start_recording`, `ask_permission`, `permission_answered`, `open_mic` and `record_sync`. `recorder/kept.rs` `forget_recordings` calls `c.mic.cancel()`.
- `microphone.rs`: `devices_for(env, mode, window)`, `real_microphone_allowed`, `RealDevices`.
- `ui/background.rs` `on_quit` calls `record_away(window_closed)` then `remove_demo_media`; `on_power` and `ui/window.rs` `on_visibility` do the same check.
- `ui/record.rs` (344): `panel`, `card`, `progress`, `preview`, `refused`, `stop`, `discard`; keys `{pre}record-{discard,stop,play,settings,retry,dismiss,card,panel,slot}`. `refused` passes the recording's kind to `open_record_settings`, not the fault's: wrong for a video with a refused microphone.
- `ui/clips.rs` (719): `Transport` (play button, track, waveform) serves recordings; `Clip` needs a message row, so it cannot draw a recording. `Clips::move_focus` returns early for a recording.
- `ui/clip_player.rs`: `toggle_recording` hard codes `ClipKind::Audio`; `free_recording`.
- `composer.rs` (716) video button near line 668 is `clip_button(.., DISABLED, ..)`; `pending_files.rs` `open_upload_menu` item `record-video` has no `.on`.
- Tests: `tests/record/{main,devices,kept,play,send,stops}.rs` with helpers `rig`, `rig_on`, `fake`, `ready`, `run`, `click`, `narrow_thread`; devices `Prompt`, `Broken`, `ByHand`, `Denied`. `video_controls_stay_disabled_and_say_why` in `main.rs` must change. New video tests go in `tests/record/video.rs`. `tests/startup.rs` asserts the exact entitlement key list.

## Design

- `slack-core::record` stays pure. `slack-camera` owns the device and its state. The app feeds events to core and draws.
- One factory (`microphone::devices_for`) supplies devices, permission status, prompts and Open System Settings. Real only as `real_microphone_allowed` says; the camera in it only when also `demo || VIDEO_CLIPS_AVAILABLE`.
- Permission first (camera, then microphone), then the device. A late "yes" starts nothing: the id must still be the one asking. No microphone or microphone refused: no capture, never a silent video.
- One capture at a time; one unsent recording per composer; one deletion rule (discard, sent, sign out by the user, a refused or cancelled start), as voice.
- One invariant, checked on every poll, on `on_visibility`, `on_close` and the power hook: if core has no active capture, or its message box is not shown, the device stops. It holds for video unchanged (`check_capture`).
- Files: `<data dir>/recordings/<id>.mov` plus `<id>.json`; the sidecar is written before capture starts.

## States

`Idle -> Asking -> Recording -> Finishing -> Preview -> Sending -> Idle`. `Asking -> Refused`. `Sending -> Failed -> Sending | Preview`.

| State | Video shows | Motion |
|---|---|---|
| Asking | the voice asking card: "Waiting for permission", only the bin. Also while the session starts | in: height `MEDIUM`, content fades `SHORT` |
| Recording | camera box with control bar (sizes under B3b) | `switcher::fade_through`; time and frames update instantly; dot does not pulse |
| Finishing | same, Stop disabled, last frame stays | opacity `SHORT` |
| Preview | video box, big play button, clip control bar, bin at its end, paused on the first frame | `fade_through` |
| Sending | preview, play and bin disabled, "Sending" | opacity `SHORT` |
| Failed | preview, reason, Retry and bin | `fade_through` |
| Refused | the refused card | `fade_through` |

Changes no input caused ask for `Tx::animated`.

## What happens to a video recording

| Event | While recording | In preview |
|---|---|---|
| Message box not shown | stop, keep (still asking: cancel) | stays with its composer |
| Quit, logout, shutdown | `stop`, `wait_finished(5 s)` inside `on_quit`, save, then `remove_demo_media` | restored at next launch |
| 5 minutes | stop, keep, "Reached the 5 minute limit" | |
| Under 500 MB free at start | refuse and say why | |
| Device interrupted or disk limit reached | keep what was saved, "Recording stopped early. What was recorded is kept." | |
| Other device failure | "Couldn't start the camera"; a file with data is kept and previewed | |
| Crash or power loss | the `.mov` should play up to the last fragment (not measured); the entry comes back with its bin | restored |
| Sign out by the user | deleted | same |
| Session expired | stop, keep, hidden | back after sign in |

## Layout, keyboard, screen reader

All as voice, already built for both kinds: narrow composer keeps both actions in the "+" menu; thread pane checked at `THREAD_MIN_W` (320 pt); Send and Enter gated in `State::submit`; scheduling disabled while a recording is open; Tab order; Esc while recording stops and keeps, never discards; focus follows a replaced button. Labels: "Record video clip", "Stop recording", "Discard recording", "Play video clip", "Remove video clip", "Recording, 0:12", "Camera preview". Windows and Linux: disabled with `UNSUPPORTED_HELP`.

Tests never open a device, a settings pane or the network. Each task is one commit, tests first, under 100k tokens. `scripts/gate fast` before each commit.

---

# Plan B: video

Done: B2a, B2b, B3a1, B3a2, B3b. Order: B2a, B2b, B3a1, B3a2, B3b, B4a, B4b, B5. (B1, the spike, is now an optional item in B2b.)

### [x] B2a. Camera crate: types and state. Model: opus
Files: `crates/camera/{Cargo.toml, src/lib.rs, src/open.rs, src/session.rs, tests/session.rs}`, root `Cargo.toml` (`members` and `default-members`). Package `slack-camera`, no dependency on Rune or `slack-core`. As built:
```rust
pub const FINISH_DEADLINE: Duration;  // 5 s
pub struct Limits { pub max_seconds: f64, pub min_free_bytes: u64 }  // default 300 and 100_000_000
pub enum CameraState { Idle, Starting, Recording, Finishing, Done { path: PathBuf, duration: f64 }, Interrupted { path: PathBuf, duration: f64 }, Failed(CameraError) }
pub enum CameraError { NoCamera, NoMicrophone, MissingUsageString, Start(String), Save(String), Unsupported }  // Display leaves the detail out
pub enum FinishReason { Asked, Limit, Other }
pub enum Frame { Bgra { w: u32, h: u32, data: Vec<u8> } }  // B2b adds Pixels(PixelHandle), cfg macos
pub type FrameSink = Box<dyn FnMut(Frame) + Send>;
pub trait CameraCapture {
    fn start(&self, path: &Path, limits: Limits, sink: FrameSink);  // path must not exist
    fn stop(&self); fn cancel(&self);  // cancel ends in Idle
    fn wait_finished(&self, limit: Duration) -> bool;  // true when it ended, well or not
    fn state(&self) -> CameraState; fn elapsed(&self) -> f64;
    fn set_waker(&self, w: Box<dyn Fn() + Send + Sync>);  // any thread; set before start
    fn tick(&self, _clock: f64) {}  // fakes only
}
pub trait Backend: Send {
    fn open(&mut self, path: &Path, limits: Limits, sink: FrameSink, events: Events);
    fn finish(&mut self);    // ask the file to close; always answered by finished or failed
    fn shutdown(&mut self);  // stop the session: the light goes off; the backend is dropped after it
}
impl Events {  // Clone + Send
    pub fn started(&self); pub fn interrupted(&self);
    pub fn failed(&self, error: CameraError);  // over, no finished follows
    pub fn finished(&self, reason: FinishReason, duration: f64, result: Result<(), CameraError>);
}
pub struct Camera;  // Camera::new(Box<dyn Backend>), Camera::with_deadline(backend, Duration), counted_in(&OpenCaptures) for tests
pub struct OpenCaptures;  // Default for tests, process() for the app
pub fn wait_idle(limit: Duration) -> bool;  // no capture of this process has a file to close or delete
pub fn unsupported() -> Box<dyn CameraCapture>;  // start ends in Failed(Unsupported)
pub fn system() -> Box<dyn CameraCapture>;       // B2a: unsupported() everywhere
```
Rules:
- Finishing has a deadline and every end calls `shutdown` once. One watcher thread per capture holds the deadline; it ends with the capture.
- Backend, sink and waker are called with no lock held, backend calls one at a time and in order. A panic in one ends the capture, never the app.
- `Failed` and `Idle` leave no file. A file with data that did not close well is `Interrupted`.
- `stop` or drop while `Starting` is a cancel. Drop while recording finishes and keeps the file.
- A discarded file is deleted at the end, again after `shutdown` and again on a late `finished`.
- A frame already being delivered when `stop` is called may still arrive.

### [x] B2b. AVFoundation backend. Model: opus
Files: `crates/camera/{Cargo.toml, src/macos.rs, src/macos/*.rs as needed, src/lib.rs}`; optional `examples/spike.rs` and `scripts/camera-spike`.
Dependencies under `[target.'cfg(target_os = "macos")'.dependencies]`, `default-features = false`, pinned `=`: `objc2` 0.6.5, `objc2-foundation` 0.3.2, `objc2-av-foundation` 0.3.2 (`std`, `AVCaptureDevice`, `AVCaptureInput`, `AVCaptureSession`, `AVCaptureSessionPreset`, `AVCaptureOutputBase`, `AVCaptureFileOutput`, `AVCaptureVideoDataOutput`, `AVMediaFormat`, `AVVideoSettings`, `AVError`, `objc2-core-media`, `objc2-core-video`, `block2`, `dispatch2`), `objc2-core-media` 0.3.2 (`CMTime`, `CMSampleBuffer`), `objc2-core-video` 0.3.2 (`CVBuffer`, `CVImageBuffer`, `CVPixelBuffer`, `CVPixelBufferIOSurface`), `block2` 0.6.2, `dispatch2` 0.3.1. Add features the compiler asks for.
Add `Frame::Pixels(PixelHandle)` on macOS: a retained CVPixelBuffer, Send, `as_ptr() -> *mut c_void`. `finish` before recording started must also answer (`finished` with an error), and backend calls may come on the delegate's queue, so they only dispatch.
Behaviour: `system()` returns `Camera::new(MacBackend)`. Before touching AVFoundation, both usage strings must be non empty in the main bundle, else `MissingUsageString`. All session calls run on a private serial queue (`startRunning` blocks). 720p preset. `AVCaptureMovieFileOutput` writes `.mov` with `maxRecordedDuration`, `minFreeDiskSpaceLimit` and `movieFragmentInterval` (5 s; a crash before the first fragment leaves nothing playable). `AVCaptureVideoDataOutput` asks for BGRA with IOSurface and Metal compatibility, discards late frames. No camera: `NoCamera`. No microphone input: `NoMicrophone`. A finish error whose `AVErrorRecordingSuccessfullyFinishedKey` is true counts as ok. Session runtime error and interruption notifications report interrupted. `wait_finished` waits on the session's condition variable and must not depend on the main queue.
Tests (pure parts only, no AVFoundation call): `no_microphone_fails_before_capture` (the device check, given lists of devices); `missing_usage_strings_fail_before_capture`; `a_finish_error_is_read_from_its_successfully_finished_key`.
Spike, only if it stays under about 100 lines and compiles as an empty `main` elsewhere: record 60 s through this crate inside the built bundle and print `phys_footprint` before, peak, after, CPU %, frames per second, file size. The script adds both usage strings to the built copy. Agents never run it.
Acceptance: fast gate green on macOS; non macOS code has no unused items (CI runs clippy with `-D warnings`); nothing was run that opens a device.
As built, checked against the SDK headers only:
- `open` also refuses, with `Start`, when camera or microphone permission is not granted yet: it never prompts, so ask first.
- `AVCaptureMovieFileOutput.availableVideoCodecTypes` does not exist on macOS. H.264 is looked up in the preview output's list for QuickTime files, which the header calls the same list.
- The session stopping by itself and an unplugged camera or microphone also interrupt.
- An Objective-C exception on the session queue is caught (`objc2`'s `exception` feature, already used by `wry`) and ends the capture.
- When BGRA is not offered the preview keeps its default format, and the app drops frames it cannot draw.
- No spike: with the bundle, the prompts and the measuring it does not fit in 100 lines.

### B3a. Video flow, gate and fake camera. Model: opus
- [x] B3a1
- [x] B3a2

As built:
- `recorder/capture.rs` holds `Device {Mic, Camera}`, `Capture`, `Asked {id, target, kind}`, `Answer {asked, of, said}` and the poll. `Device::stop` returns how the file closed, or `None` while a camera is at it; `end_capture` saves.
- `FakeCamera` is a handle over `slack_camera::Camera` with a scripted backend: `with_deadline`, `hold_start`, `hold_finish`, `holds_a_file`, `release_finish`, `fail`, `end`, `interrupt`, `built`, `released`. `FakeDevices::{with_camera, refuse}`. Tests call `State::{start_video, set_video_available}`.
- Each `FakeCamera` counts its own open captures; quit asks `Devices::wait_idle`. `State::demo_media` gives a test its own folder for a quit to remove.
- While a camera closes its file, kept or cancelled, every record button is off (`can_record`). A kept one shows its card with Stop off and the bin on.

Files: core `record.rs`, `record/view.rs`, `record/tests.rs`, `lib.rs`, `demo/clips.rs`; app `Cargo.toml`, `microphone.rs`, `ui/recorder.rs`, new `ui/recorder/capture.rs`, `recorder/devices.rs`, new `recorder/camera_fake.rs`, `recorder/kept.rs`, `ui/record.rs` (settings kind only), `ui/background.rs`, `tests/record/{main.rs, video.rs}`, `tests/ui_boundary.rs`.
Core: `pub const VIDEO_CLIPS_AVAILABLE: bool = false;` and `pub fn video_available(demo: bool) -> bool`; `fault_of` maps the crate's error texts (define `Display` to match: no camera is `NoDevice(Video)`, no microphone is `NoDevice(Voice)`); a video `Interrupted` uses the "stopped early" note; `(Recording, Finished)` at 299.5 s or more adds the limit note; `pub fn demo_video() -> &'static [u8]`.
App:
- `Devices::camera(&self) -> Box<dyn CameraCapture>` with a default of `slack_camera::unsupported()`, so test devices need no change. `FakeDevices` returns the fake camera: each `tick` pushes a drawn BGRA figure and advances `elapsed`; `stop` writes `demo_video()` to the path and is `Done` at once. A field lets tests hold the finish, fail with `NoCamera`, or refuse a permission.
- `RealDevices { camera: bool }`, set from `fn real_camera_allowed(mode) = video_available(mode.demo)`. When false: `camera()` is unsupported, permission and request answer `Restricted`. When true: permission through `rune::privacy`. Add `slack_camera::system` to `REAL_MIC_CALLS`.
- `State` keeps `video: bool` from `video_available(self.demo)` (test support setter `set_video_available`). `record_pressed` and `start_recording` take a `RecordKind` and return early for video when it is false.
- Move capture, open, stop and the poll rules into `recorder/capture.rs`; `Capture.device` is `enum {Mic(Box<dyn MicCapture>), Camera(Box<dyn CameraCapture>)}`. Video permission answers camera first, then microphone; each answer carries its kind.
- `StopCapture` for a camera calls `stop()` and keeps the capture. The poll maps Starting and Finishing to `CaptureState::Idle`, Done to `Stopped`; on Done, Interrupted or Failed it saves (`save_recording`) and drops the capture. The camera waker goes to `record_wake`, so the file is saved with no window. `CancelCapture` and `forget_recordings` call `cancel`.
- `on_quit`: after `record_away`, `State::finish_capture(tx, 5 s)` waits, reads the result and saves, before `remove_demo_media`.
- Open Settings on a card uses the fault's kind.
Tests in `record/video.rs`, driven through `start_recording` (the button comes in B3b): `video_records_and_reaches_preview` (a `.mov` and a finished Video sidecar); `a_denied_camera_shows_the_camera_card`; `a_denied_microphone_stops_video_before_capture` (no camera built, card and its settings request are the microphone's); `no_camera_shows_the_card`; `switching_away_releases_the_camera` (finish held: Finishing, then Preview when released); `a_video_stopped_by_closing_the_window_is_saved`; `quit_waits_for_the_video_with_a_deadline` (answering: saved before demo media goes; never answering: returns, and the sidecar stays for restore); `video_cannot_start_when_it_is_off` (no permission asked, no camera built). Core: `video_is_off_on_a_real_account`, `a_camera_that_ends_at_the_limit_says_so`, `a_video_that_stops_early_is_kept_with_its_note`, `camera_errors_show_their_cards`. Unit test in `microphone.rs`: `a_real_account_never_gets_the_real_camera`.
Acceptance: all voice tests pass unchanged; `recorder.rs` stays under 800 lines.

### [x] B3b. Video in the message box. Model: opus
As built:
- `recorder/picture.rs`: `Picture` holds the surface and makes the frame sink. The surface keeps the newest frame only. It goes with the card that fades out, or at once when no card shows (`State::end_picture`).
- `State::{can_record_kind, record_help(kind), camera_picture}`. The box is `{pre}record-camera` (`record-preview` is the preview's fade slot). `record_button` serves both buttons. Stop and the bin are probed from the bar's rect, `card_key` marks the bar.
- A frame wakes the app for the poll, which returns false: no view is built or laid out, the window is painted again whole. Rune has no repaint of the surface alone. A fake camera draws at `RECORD_TICK`.
- `RecordEvent::Lost` when no file with data is left after a failed save.

Files: new `ui/record/video.rs`, `ui/record.rs`, `composer.rs`, `pending_files.rs`, `ui/recorder.rs` and `recorder/capture.rs` (surface, probes), `tests/record/{main.rs, video.rs}`.
- Composer button and "+" item call `record_pressed(.., Video, ..)` when `state.video` and recording is supported, else disabled with `VIDEO_HELP` or `UNSUPPORTED_HELP`. Add a `video_button` helper beside `mic_button`.
- The capture holds a `NativeSurface` (mirrored); the frame sink pushes BGRA with `push_bytes`, macOS pixel buffers with `unsafe PixelBuffer::from_raw` then `push` (drop a frame that fails). `set_waker` on the surface.
- Sizes from 74e6905 (logical pt; `z(v)` is `v * 1.25`): panel full width, padding x 12, bottom 12. Camera box full width, max 360 x 202.5 (`CARD_W`, `z(162)`), radius 8 (`IMAGE_RADIUS`), clipped, keeps 16:9 when narrower. Control bar inset 7.5 from left, right and bottom; padding left 12.5, right 2.5, y 2.5; gap 7.5; radius 7.5; `overlay_button_fill()`. In it: red dot 10, time 13.125 pt weight 600 white, spacer, bin (40 pt, white), Stop (40 pt). The mockup drew a red circle with a new stop icon; use main's voice Stop instead (`icons::CHECK` on `accent_blue`).
- `look_for_card` probes assume the short voice card. For video probe the centres of Stop and the bin.
Tests: `the_video_button_records_in_demo`; `the_video_controls_are_off_on_a_real_account_and_say_why` (button and menu item, help `VIDEO_HELP`; replaces `video_controls_stay_disabled_and_say_why`); `the_camera_box_shows_stop_and_bin`; `the_plus_menu_records_video_in_a_narrow_thread` (box inside the thread composer's width); `a_covered_camera_box_stops_recording` (in `stops.rs` style).
Acceptance: fast gate green; a demo `--script` snap shows the figure in the box.

### [x] B4a. Preview, permissions files.
As built:
- `ui/clips/transport.rs` holds `Transport` (play, position bar, video bar, big button), shared by messages and recordings.
- `ui/clip_player/posters.rs`: one still player per video recording on screen, synced by the record poll. It goes with its card or before its files. A failed one is remembered until the recording goes.
Files: `ui/record/video.rs`, `ui/clips.rs` (visibility of `Transport` pieces only), `ui/clip_player.rs`, `recorder/send.rs`, `packaging/macos/Info.plist.in`, `packaging/macos/entitlements.plist`, `tests/record/video.rs`, `tests/startup.rs`.
- Preview: box of core's video box for a 16:9 clip (288 x 162 design units, 360 x 202.5 pt, max the panel width), `.video(player, SurfaceFit::Fit)`, big play button 55 pt (`BIG_PLAY`), then the clip control bar while playing, bin at its end. Idle uses a poster `Player::file` held per recording id, dropped in `free_recording` before the file is deleted.
- `toggle_recording` passes the recording's kind. Focus moves from the big button to the bar's play, since `move_focus` ignores recordings.
- `NSCameraUsageDescription` "Rusty Slack records video clips you choose to send." and `com.apple.security.device.camera`, app signature only. The microphone string already names video.
Tests: `the_video_preview_plays_and_pauses` (fake players of `tests/clip_rig`, started as Video); `removing_it_frees_the_player_and_deletes_both_files`; `a_video_that_cannot_play_can_still_be_removed`; `focus_follows_the_preview_play_button`; `a_sent_video_leaves_no_files`; `the_plist_has_the_camera_usage_string`; `the_entitlements_name_the_camera` (update the exact key list in `only_the_app_signature_gets_the_microphone_entitlement`).
Acceptance: fast gate green.

### [x] B4b. Snaps.
As built:
- `microphone::demo_devices` reads `RUSTY_SLACK_DEMO_CAMERA=waiting|denied`, only in the demo; `demo/uploads.rs` reads `send-fails`. A demo with `RUSTY_SLACK_DEMO_DEVICES=1` gets the real devices and ignores `waiting` and `denied`; `send-fails` holds with either.
- The bin of the video preview is one element, so it keeps the focus when the bar comes and goes.
- The 20 snaps are 1200x800 pt at 2x; the narrow ones use `RUSTY_SLACK_DEMO_OPEN=CDEMOGEN`. No private page: the paths are the deliverable.
Files: `main.rs`, `microphone.rs` or `recorder/camera_fake.rs`, core demo upload (`demo/uploads.rs`), `docs/motion.md`.
- A demo only env, read like `RUSTY_SLACK_DEMO_UPDATE`: `RUSTY_SLACK_DEMO_CAMERA=waiting|denied|send-fails` (waiting: the permission request never answers; denied: camera refused; send-fails: the demo upload returns its `demo_error`).
- States by script (`--script f.json --frames 45 --size 1200x1400 --settle`, as `scripts/gate`): recording is a tap on `composer-video`; preview adds a tap on `record-stop`; failed adds `send-fails` and a tap on `composer-send`; waiting and refused are the env plus the first tap. Thread: open a thread, `down`/`drag`/`up` on `inspector-grip` as `narrow_thread` does, then tap `thread-composer-plus` and `record-video`. `RUSTY_SLACK_DEMO_OPEN` picks the channel.
- Shoot recording, waiting, preview, failed, refused, each light and dark, channel and narrow thread (20 images, scratchpad), compare to the sizes in B3b and B4a, put them on a private page for Casper.
- `docs/motion.md`: add video to the recorder bullet.
Tests: `the_demo_camera_env_is_ignored_without_demo`.
Acceptance: images on the page; measured box sizes within 1 pt.

### [ ] B5. Close and land.
Files: `docs/{live-testing.md, decisions.md, platforms.md}`, `README.md`, this file.
- `docs/live-testing.md` gets "## Video recording" after "## Voice recording" with the steps below.
- decisions: the camera library; video off on real accounts until checked. README keeps "Recording video clips (#106)" under Coming while the constant is off. platforms: macOS only.
- Follow-up issues: run the spike and live check, then flip `VIDEO_CLIPS_AVAILABLE` (moves the README line).
- Review, full gate, land, delete this file.

Live check steps (for `docs/live-testing.md`):
1. `scripts/run`, quit, then `open -n "target/debug/Rusty Slack.app" --env RUSTY_SLACK_DEMO=1 --env RUSTY_SLACK_DEMO_DEVICES=1`. Reset prompts with `tccutil reset Camera <bundle id>`.
2. The camera prompt names Rusty Slack (also in a signed build); the light is on only while recording; preview has sound and lips match.
3. Refuse the camera, then the microphone. Record during a call. Close the lid. Kill the app while recording and relaunch: does the file play?
4. Run the spike. Agent: `footprint rusty-slack` before, during, after. Stop and reconsider if recording adds over 80 MB or 25% of a core, or stays over 20 MB above idle after stop. Fallback: two data outputs plus `AVAssetWriter` behind `Backend`.
5. Real account, with a local uncommitted `VIDEO_CLIPS_AVAILABLE = true`: quit while recording and reopen; send one to your self DM. Judge motion and the preview.

---

## Open points, with the default taken

| Point | Default | Cost if wrong |
|---|---|---|
| Land before the live check? | Yes: the constant keeps real accounts off | video code on main that nobody has seen on a camera |
| Real account checks while off | local uncommitted flip for the check | one extra build |
| Finish callback queue | assumed not main; `wait_finished` blocks | if main: quit takes 5 s and relies on fragments. Fix inside the crate |
| Asking and starting look | the voice asking card, no empty video box | a drawing change |
| Preview mirrored, playback not | yes, as the ruling's plan | one call |
| Note when the disk or a device ends a video | one note for both | copy |
| Disk limit while recording | 100 MB | one number |
| Fragment interval | 5 s | one number |
| Stop button in the camera box: mockup red square or voice's blue check | voice's blue check | one glyph and fill |
| Pixel buffers in the camera crate | `PixelHandle` waits for B2b, which brings the bindings | nothing: B3a comes later |
| A recording path that already exists | the start fails and the file stays | one check |
| Camera errors without a card of their own (no usage string, unsupported, save) | "Couldn't start the camera" with "Try again" | one match arm |
| How snaps reach states | the demo env of B4b | demo only code |
| A cancelled camera still closing its file | the record buttons stay off until it is gone, at most 5 s | one check in `can_record` |
| A camera whose device went away, while its file closes | the card stays as recording with a still time, then the preview with its note | one core event |
| A recording whose file is lost at the stop | the preview with "Couldn't save the recording.", voice too | copy, or a card of its own |
| Picture as the camera box leaves | the last one fades out with the box | one call |
| Bin of the video preview before and after it plays | a corner button where the bar's end is | one layout |
| Length on the still preview | bottom left, as a message's video | one badge |
| Video preview with no file, or unplayable | a dark box with the bin, "Can't play this here" only when unplayable | copy |
| A press on the preview's picture | plays or pauses, as a message's video | one element |
| Glyph of a video refused for its microphone | the video glyph; only Open Settings follows the fault | one line in `record.rs` |

## Lasting choices (for Casper)

- Sent format: `.mov` (H.264 and AAC, 720p) as an ordinary file. Files already sent stay that way; Slack clients may play `.mov` less well than `.mp4`.
- One `unsafe` call in `crates/app` (`PixelBuffer::from_raw`), because only the app may depend on Rune.
- The app ships the camera usage string and entitlement while video is still off on real accounts.
- Crate licences are checked by hand only (no `deny.toml`). The new crates are Zlib, Apache-2.0 or MIT.

---

## Later: the official clip format

Not part of this plan: #131. Steps, with Casper:
1. He records one voice and one video clip with the official client in his self-DM. An agent reads `slack-live call files.info`: subtype, mimetype, `duration_ms`, waveform.
2. `slack-live self files.upload` of a test `.m4a` and `.mov`: do they show as clips?
3. If not: extend `slack-live` with the web-only `files.getUploadURL` and `subtype` (rebuild, one Keychain prompt), then add it to slack-api (response key `file`, unverified). A web-only method is Casper's call. Video may need a `.mov` to `.mp4` remux.
4. Switch the send to the clip form, then check one of each on Casper's phone.
