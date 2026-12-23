# Record video clips (#106)

Voice recording is done. This is what is left: video.

## State

- Voice is on main: core's `record` module (`crates/core/src/record.rs` and `record/`: state machine, files, view data, messages), `sync/recording.rs` (sending), `crates/app/src/ui/recorder.rs` and `recorder/` (devices trait, stop rules, restore, send), `ui/record.rs` (the panel), `src/microphone.rs` (the real microphone, the only place that may call it) and `crates/app/tests/record/`.
- Core already knows `RecordKind::Video`, its cards, labels and free space floor. The video buttons and menu items are disabled.
- **Recheck every code reference in Plan B before it starts.** They were written before voice was built, against the branch `clips` at 86659e8, and name files such as `app/tests/record.rs` that are now folders.
- **The picture gate is still open**: Casper has not approved a picture of the video preview.
- Look: the mockup page and the branch `record-mockup` (74e6905). Do not merge that branch: copy sizes and layout only.

Settled by Casper: recorder inside the message box as in the mockup; a recording is sent as an ordinary file, also on real accounts; unsent recordings stay on disk until sent or deleted, and a launch message names the conversation; switching channel stops and keeps.

Built as a default (docs/decisions.md): a window that is minimized, hidden or fully covered also stops and keeps.

## Rune facts that still count

| Fact | What to do |
|---|---|
| `Tx::open_url` refuses `x-apple.systempreferences:` | `rune::privacy::open_system_settings` in the real devices only |
| The microphone's `stop` and `cancel` block up to 5 s, then `Err` | `on_quit` calls `stop()` directly; the camera needs its own deadline (`wait_finished`) |
| `on_quit_cleanup` is skipped on logout and shutdown | finish the file in `on_quit` |
| `on_visibility(false)` covers minimize, Cmd+H and a fully covered window, and cannot tell them apart | all of them stop and keep |
| Poll and due timers run while minimized or covered, perhaps late (App Nap) | the camera's own limits end the file, no timer of ours |
| The headless clock is per thread and moves with `Runtime::frame` | record tests set `rt.poll = Some(ui::poll)`; announcements read with `take_announcements` |

## Scope

In: macOS, camera video (`.mov`) in the channel and thread composers. Preview, delete, record again, send as an ordinary file. Refused, missing and failed states. Recordings survive quit.

Out: screen recording, pause and resume, device picker, effects, transcripts, trimming, separate recorder window, New message pane and edit box (buttons disabled), Windows and Linux recording, the official clip format (see Later).

## Design

- `slack-core::record`: pure state machine, limits, recording files. No devices, no Rune.
- `app`: holds `rune::Recorder` or the camera, feeds events to core, draws.
- One factory (like `tray::sink_for`) supplies **devices, permission status, permission prompts and Open System Settings** (`rune::privacy`). Real only in a window, outside `CLAUDECODE`, and either a real account or `RUSTY_SLACK_DEMO_DEVICES=1`. Everything else gets fakes, so a demo or test never raises a real prompt. `Recorder::fake` alone is not enough: the static `Recorder::permission` and `request_permission` still use the real backend in a window.
- Ask permission through the factory first, then start the device. A late "yes" never starts capture: check the recording id is still the one in Asking.
- One capture at a time in the whole app. One unsent recording per composer; both record buttons are disabled while it exists.
- **One invariant**, checked on every poll: if core has no active capture, or its message box is not shown, the device stops. Not shown: channel or workspace switch, a view or search covers it, New message pane, thread closed or covering the channel, sign-in screen, window closed, sleep, screen lock, fast user switching (`PowerEvent::SessionInactive`). Also not shown: window minimized, hidden or fully covered (`on_visibility(false)`), image viewer, large clip view, the emoji and GIF picker of the same message box, and any dialog that hides both the dot and Stop. Other dialogs keep recording. The same check also runs from `on_visibility`, `on_close` and the power hook, because a closed window may get no poll.
- **One deletion rule.** A recording's files are deleted only on: discard, sent, sign-out by the user, a start that was refused or cancelled. A session that expired keeps them, and signing in again keeps them. Never by age. (A sidecar whose media file is missing or has length 0 is a start that never happened; any other IO error keeps both.)
- Files: `<data dir>/recordings/<id>.{m4a,mov}` plus `<id>.json` (team, composer key, kind, **real file name**, duration, levels, finished). `id` is a unique string (time, pid, counter). The target is team plus the existing `composer_key` (`drafts.rs`). The sidecar is written before capture starts, with the extension the device will really write. No secrets in it. Demo and tests use a temp dir, removed on quit.

## States

`Idle -> Asking -> Recording -> Finishing -> Preview -> Sending -> Idle`. `Asking -> Refused(reason)`. `Sending -> Failed -> Sending | Preview`. No paused state. `Finishing` is instant for voice.

| State | Shows | Motion |
|---|---|---|
| Idle | nothing | panel out: fade `SHORT`, height `Motion::size(MEDIUM)` |
| Asking | card or video box, "Waiting for permission", **only the bin** | in: height `MEDIUM`, content fades `SHORT` |
| Recording | mockup 2 or 4 | swap `switcher::fade_through`; bars (every 100 ms), time and frames update instantly; dot does not pulse |
| Finishing | same, Stop disabled | opacity `SHORT` |
| Preview | mockup 3; video: the approved picture | `fade_through` |
| Sending | preview, controls disabled, "Sending" | opacity `SHORT` |
| Failed | preview, reason, Retry and bin | `fade_through` |
| Refused | mockup 5 | `fade_through` |

Changes no input caused ask for `Tx::animated` (docs/motion.md, Rune notes). Record all of this in docs/motion.md.

## What happens to a recording

| Event | While recording | In preview |
|---|---|---|
| Message box not shown (list above) | stop, keep (Asking or starting: cancel) | stays with its composer |
| Quit, logout, shutdown | finalize inside `on_quit` (Rune bounds `stop` at 5 s), before `remove_demo_media`, keep | restored at next launch |
| 5 minutes | stop, keep, "Reached the 5 minute limit" | |
| Less than the free space floor at start | refuse to start and say why. No later checks for voice | |
| Device interrupted | keep what was saved, "The microphone changed, so recording stopped" | |
| Any other device failure | "Couldn't start the microphone/camera"; a file that holds data is kept and previewed | |
| Crash or power loss | voice does not play (m4a is only playable once finalized): the entry comes back with its bin. Video: measured in B1 | restored |
| Sign-out by the user | deleted; the confirm dialog says so | same |
| Session expired | stop, keep, hidden | hidden, back after sign-in |
| Message or thread root deleted | | kept; shown when its composer is shown |

`on_quit`, not `on_quit_cleanup`: Rune skips the cleanup hook on logout and shutdown.

Restore: any non-empty file, read off the UI thread; record buttons stay disabled until it is done. No playability check: a broken file fails in the player and has a bin. Recordings of a workspace that is not signed in stay hidden. One launch message, shown once that workspace's conversations are loaded, names the newest kept recording's conversation and "and N more".

Limits: 300 s; free space floor 50 MB voice, 500 MB video.

## Permission cards

| Case | Card (mockup 5 shape) | Buttons |
|---|---|---|
| Denied | "Rusty Slack can't use the microphone/camera", "Allow it in System Settings, then try again." | Open System Settings, Dismiss |
| Restricted | same title, "This Mac doesn't allow it." | Dismiss |
| No device | "No microphone/camera found" | Dismiss |
| Start fails (includes in use) | "Couldn't start the microphone/camera" | Try again, Dismiss |
| Disk full | "Not enough free space to record" | Dismiss |

## Layout, keyboard, screen reader

- Narrow composer: `bottom_row` drops the video/mic group. Add "Record video clip" and "Record audio clip" to the "+" menu (`State::open_upload_menu`, `ui/pending_files.rs`), always, disabled under the same rule as the buttons.
- Thread pane: same panel, checked at `THREAD_MIN_W` (mockup 6).
- Send and Enter are both gated in `submit` (`State::submit`, `ui/commands.rs`), not only on the button. A recording in progress blocks both. **Scheduling is disabled while a recording is open** (`can_schedule` in `composer.rs` `build`; `State::schedule_target`, `ui/schedule_modal.rs`).
- All controls in Tab order, Space and Enter press them. Esc while recording stops and keeps (root `on_key_preview` in `ui/window.rs`), wherever the focus is, unless a menu, autocomplete or search menu is open; Esc never discards.
- Focus follows a replaced button (record to Stop, Stop to Play). The voice preview needs its own focus move: `Clips::move_focus` handles video only.
- Labels: "Record audio clip", "Record video clip", "Stop recording", "Discard recording", "Play voice clip", "Remove voice clip", "Remove video clip", "Recording, 0:12", "Camera preview", "Dismiss". `tx.announce` (polite) on started, stopped, reached limit, failed, sent.
- Windows and Linux: buttons and menu items disabled (`None` action), help "Recording isn't available on this system yet".

Smaller defaults: discard has no confirm. Sending and Failed reuse the pending strip's words and `card_button`. Attached files and text go with a recording in one message. Video is sent the same way as voice.

Tests never open a device, a settings pane or the network: fake devices, temp dirs, mock server. Agents run headless. Demo snaps pick a state by driving the fake. Estimates are agent wall time; each task is one commit, tests first, under 100k tokens.

---

# Plan B: video

Order: B1, B2, the picture, B3, B4, one after another.

New crate `crates/camera` (`slack-camera`): AVFoundation through objc2, macOS only, no Rune. objc2-av-foundation, -core-media, -core-video are 0.3.2, Zlib/Apache-2.0/MIT. `objc2` 0.6.5 is already in the lock file.

### [ ] B1. Spike: camera preview plus file output (45 min, Casper present). Model: opus
Files: `crates/camera/{Cargo.toml,src/lib.rs,examples/spike.rs}`, `scripts/camera-spike`, workspace `Cargo.toml`.
Runs inside the `scripts/run` bundle: the script puts the spike binary into the built `Rusty Slack.app` and adds the camera and microphone usage strings to that built copy only, then Casper launches it with `open -n`. 3 s idle, 60 s recording with `AVCaptureMovieFileOutput` and `AVCaptureVideoDataOutput` on one 720p session, stop, 5 s idle, then 5 short rounds. It writes: `phys_footprint` before, peak, after; CPU %; frames per second; file size; track codecs. Also: does a killed process leave a playable `.mov`, do `maxRecordedDuration` and `minFreeDiskSpaceLimit` end the file cleanly, and on which queue does the finish callback arrive.
Stop and go back to Casper if (proposed): both outputs cannot run together; recording adds over 80 MB or over 25% of one core; footprint stays over 20 MB above idle after stop or grows each round; the file does not play in Rune's `Player`. Fallback to present: two data outputs plus `AVAssetWriter` (about 200 more lines).
Acceptance: numbers written into this plan; go or no-go.

### [ ] B2. Camera crate (45 min). Model: opus
Files: `crates/camera/src/{lib.rs,macos.rs,fake.rs}`, workspace `Cargo.toml`.
```rust
pub enum CameraState { Idle, Starting, Recording, Finishing, Done { path: PathBuf, duration: f64 }, Interrupted(PathBuf, f64), Failed(CameraError) }
pub enum CameraError { NoCamera, NoMicrophone, MissingUsageString, Start(String), Save(String), Unsupported }
pub enum Frame { Pixels(OwnedPixelBuffer /* retained CVPixelBuffer, Send */), Bgra { w: u32, h: u32, data: Vec<u8> } }
pub trait CameraCapture { fn start(&self, path: &Path, limits: Limits, sink: FrameSink); fn stop(&self); fn cancel(&self); fn wait_finished(&self, limit: Duration) -> bool; fn state(&self) -> CameraState; fn elapsed(&self) -> f64; fn set_waker(&self, w: Box<dyn Fn() + Send + Sync>); }
```
Output is `.mov`. Frames own a retained buffer, never a raw pointer. Session calls run on the crate's own thread (`startRunning` blocks). Late frames are dropped. Finishing has a deadline and **always stops the session**, so the light goes off. `Limits` sets `maxRecordedDuration` and `minFreeDiskSpaceLimit` (no timer of ours). A finish callback with an error is a success when its "successfully finished" key is true. No microphone or microphone refused: no capture, never a silent video. `movieFragmentInterval` set (verified in B1). It checks the plist keys before touching AVFoundation.
Tests (fake and pure parts): `stop_reaches_done_after_finishing`; `a_finish_that_never_answers_stops_the_session_at_the_deadline`; `an_error_marked_successfully_finished_is_done`; `cancel_deletes_the_file`; `stop_while_starting_abandons_the_start`; `drop_releases_and_keeps_a_finished_file`; `no_microphone_fails_before_capture`; `no_frame_arrives_after_stop`.

### [ ] Picture (25 min, then Casper). Gate for B3 and B4
A picture on the real UI of the video preview, waiting and failed looks, on a private page. Proposed preview: the built clip video box (`video_box`), big play button, the clip control bar, a bin at its end, paused on the first frame. The video button and menu item stay disabled until Casper approves.

### [ ] B3. Video in the message box (45 min). Model: opus
Files: `ui/recorder.rs`, `ui/record.rs`, `composer.rs`, `pending_files.rs`, `main.rs`, `app/tests/record.rs`.
`Devices` gains `camera()`. Permission through the factory, camera then microphone. `NativeSurface` preview, `SurfaceFit::Fill`, mirrored (the file is not). The app turns the owned buffer into Rune's `PixelBuffer`. Fake camera pushes a drawn BGRA figure and writes the demo mp4 from core's demo content under a `.mov` name. Quit uses `wait_finished` inside `on_quit`.
Tests: `video_records_and_reaches_preview`; `a_denied_camera_shows_the_camera_card`; `a_denied_microphone_stops_video_before_capture`; `no_camera_shows_the_card`; `switching_away_releases_the_camera`; `quit_waits_for_the_video_with_a_deadline`; `headless_never_builds_the_real_camera`.
Acceptance: snaps match mockup 4, 5 and the waiting picture, channel and narrow thread.

### [ ] B4. Video preview, permissions, close and land (45 min plus Casper)
Files: `ui/record.rs`, `clips.rs`, `Info.plist.in`, `entitlements.plist`, `app/tests/{record.rs,startup.rs}`, docs.
`NSCameraUsageDescription` "Rusty Slack records video clips you choose to send." and `com.apple.security.device.camera`, app signature only.
Tests: `the_video_preview_plays_and_pauses`; `removing_it_frees_the_player_and_deletes_both_files`; `a_video_that_cannot_play_can_still_be_removed`; `the_plist_has_the_camera_usage_string`; `the_entitlements_name_the_camera`.
Then: docs (decisions: camera library; README; platforms), snaps in both themes, follow-ups, review, live check, land, delete this file.

Live check (Casper): camera prompt names Rusty Slack (also in a signed build); light on only while recording; preview has sound and lips match; refuse camera, then microphone; record during a call; close the lid; on a real account quit and reopen; send one to your self-DM; judge motion and the preview. The agent measures memory with `footprint rusty-slack`.

---

## Later: the official clip format

Not part of this plan: #131. Steps, with Casper:
1. He records one voice and one video clip with the official client in his self-DM. An agent reads `slack-live call files.info`: subtype, mimetype, `duration_ms`, waveform.
2. `slack-live self files.upload` of a test `.m4a` and `.mov`: do they show as clips?
3. If not: extend `slack-live` with the web-only `files.getUploadURL` and `subtype` (rebuild, one Keychain prompt), then add it to slack-api (response key `file`, unverified). A web-only method is Casper's call. Video may need a `.mov` to `.mp4` remux.
4. Switch the send to the clip form, then check one of each on Casper's phone.
