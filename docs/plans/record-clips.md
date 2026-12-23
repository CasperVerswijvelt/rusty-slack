# Record voice and video clips (#106)

Two plans in one file. **Voice** lands on its own. **Video** builds on it.

Voice code references are to main `ece71bd` (Plan B: branch `clips` at 86659e8). Look: the mockup page and `record-mockup` (74e6905). Do not merge that branch: it draws with `clips::{play_button, waveform, Clip}` from the clips mockup, and the built `clips` has different, message-bound ones. Copy sizes and layout only.

## Preflight

Voice references checked against main `ece71bd`, Rune `f3cee29`, `app-actions` `52d2dc1` and `signed-release` `8118fb1`. Plan B is unchecked: recheck it before it starts. The task text below already has these defaults.

Settled by Casper: recorder inside the message box as in the mockup; voice only now, every video button and menu item stays disabled; a voice recording is sent as an ordinary audio file, also on real accounts; unsent recordings stay on disk until sent or deleted, and a launch message names the conversation; switching channel stops and keeps.

**For Casper (default applied):** `on_visibility(false)` covers minimize, Cmd+H and a window fully covered by other windows, and Rune cannot tell them apart. The draft kept recording when minimized, which breaks "never on without a visible recorder". Default: **stop and keep**. Cost if wrong: switching to an app that covers the window ends a recording; flipping it is one line and one test.

### Rune facts that change the plan

| Fact | Adaptation | Cost if wrong |
|---|---|---|
| The fake recorder writes `.wav` beside the `.m4a` path, and `Recorder::path()` still says `.m4a` | `MicCapture::file_ext()`; the sidecar names that file before capture | restore removes the sidecar: recording lost |
| `Tx::open_url` refuses `x-apple.systempreferences:` | `rune::privacy::open_system_settings(SystemSettingsPane::Microphone)` in the factory (headless records it, `take_open_settings_requests`) | dead button |
| `start()` prompts by itself when undetermined; there is no "no device" status | factory asks first and starts only on granted; core maps "no microphone is connected" to `NoDevice` | surprise prompt, wrong card |
| `Starting` comes before `Recording`; `stop()` while starting abandons the take and returns `Err` | `Started` only on `Recording`; hidden while starting cancels; `set_waker` from A3a | bar shows recording with no sound |
| `stop` and `cancel` block up to 5 s, then `Err`; the recorder thread still stops later | call `stop()` directly in `on_quit`, no helper thread (it would not see the headless clock) | quit takes 5 s when the device hangs |
| Poll and due timers run while minimized or covered | drop the fallback timer (App Nap delay unverified: live check) | cap or stop runs late |
| The headless clock is per thread and moves with `Runtime::frame` | record tests set `rt.poll = Some(ui::poll)` like `clip_rig`; announcements read with `take_announcements` | tests pass or fail for the wrong reason |

### Gaps, each with its default

| Gap | Default | Cost if wrong |
|---|---|---|
| Image viewer and large clip view cover the recorder; "dialog on top" keeps recording | those two stop it; other dialogs and popovers keep it | hidden live mic |
| Display sleep or screensaver without lock has no `PowerEvent` | accept: the 5 minute cap bounds it | mic on up to 5 minutes |
| `put_core` and `remove_workspace` replace `WsUi` | `Records` and the capture live on `State`; the check reads the real active workspace and never runs inside `State::at` | orphan capture, or a false stop |
| Fake permission that answers late is needed; `FakeMicrophone` answers at once | the test brings its own `Devices` | untested late yes |
| "Try again" had no event; `DiskFull` had no card | `Retry` in `Refused(StartFailed)` begins a new id; card "Not enough free space to record", Dismiss | dead button |
| `stop()` returns `Err` | go to Preview with the last elapsed, keep the file, drop the handle | a preview that does not play, with its bin |
| Restored entries have no way into `Records` | `Records::restore(entry)` | kept files never shown |
| Restore runs off thread and can race a new start (sidecar before media) | record buttons disabled until restore is done; delete only on `NotFound` or length 0, never on another IO error | a live recording deleted |
| A crash leaves a non-empty, unfinalized `.m4a` | it is restored with no length or bars, does not play, has a bin | none: visible, not silent |
| Sign-out: the app owns recordings, core `forget_team` does not | app cancels or stops capture, deletes the team's files, then sends `Command::SignOut` | files or mic outlive the account |
| One `recording_sent` slot can lose one of two sends | a list of `(seq, id, ok)`; unknown ids ignored | stuck in Sending |
| Core can drop `SendRecording` (unknown conversation, no session, 10 file limit, send running, workspace replaced or signed out) | every path answers failed; a replaced or signed out core moves Sending to Preview | stuck in Sending, no bin |
| Removing the failed pending file loses `share_msg_id` and `maybe_shared` | core keeps it, hidden from the strip (also while sending); Retry reuses it, Discard sends `RemovePending` | a double post after a lost reply |
| Esc also closes menus, autocomplete and search | Esc stops recording only when none of those is open | two things close at once |
| A conversation that was left or removed has no place to show its recording | accept: the file stays until sign-out; the launch message still names it | disk use |
| Leading `/` with a recording attached | sent as text, as with files | a command not run |

### App holds no logic

The draft put decisions in `ui/recorder.rs`. These go to `slack-core::record`, tested there: whether the message box is shown (`recorder_shown(view, flags)`, like `clip_still_shown`), recorder state and error text to event (core mirrors the states, it cannot see Rune), level sampling into bars, time and accessible labels, card text and buttons per `Fault`, `can_record`/`can_send`/`can_schedule`, free space threshold, launch message text. The real or fake factory gate stays in app, as `tray::sink_for` does.

### Branches not landed

| Branch | What moves under voice | Default | Cost if wrong |
|---|---|---|---|
| `app-actions` | already conflicts with main (`workspaces.rs`, `demo/mod.rs`, `sync/channels.rs` among others). New `sync/outgoing.rs` takes `send_composer` (main has it in `sync/writes.rs`); `Dialog` gets `ok_label: String`, `cancel_label`; `ViewState`, `WsUi`, `modal_kinds`, `overlay_open`, `intake.rs`, `set_active`, window layers and `OWN_MODAL` grow; `composer.rs` `bottom_row` unchanged | do not wait for it; keep voice code in new files (`ui/record.rs`, `ui/recorder.rs`, `sync/recording.rs`) | whoever lands second resolves; `intake.rs` passes 800 lines |
| `signed-release` | APP_ID and `Info.plist.in` bundle id change; `scripts/package` codesign lines shift but do not change; `docs/release.md` and `tests/startup.rs` also edited | A1 can go first; live check A6 after it lands | microphone grant given to the old id |

`ui/composer.rs` (712), `intake.rs` (734) and `clip_player.rs` (750) are near the 800 line test: new code goes in new files.

## Scope

In: macOS. Voice (`.m4a`) and camera video (`.mov`) in the channel and thread composers. Preview, delete, record again, send as an ordinary file. Voice first: video controls stay disabled until Plan B. Refused, missing and failed states. Recordings survive quit.

Out: screen recording, pause and resume, device picker, effects, transcripts, trimming, separate recorder window, New message pane and edit box (buttons disabled), Windows and Linux recording (buttons disabled), the official clip format (see Later), the bundle id rename.

## Depends on

- `clips` is on main (`ClipPlayer`, `clip::wave_bars`, `clip::time_label`).
- `app-actions` and `signed-release` are not landed: see Preflight.
- `pr-117` (fonts) may move text widths.

## Design (both plans)

- `slack-core::record`: pure state machine, limits, recording files. No devices, no Rune.
- `app`: holds `rune::Recorder` or the camera, feeds events to core, draws.
- One factory (like `tray::sink_for`) supplies **devices, permission status, permission prompts and Open System Settings** (`rune::privacy`). Real only in a window, outside `CLAUDECODE`, and either a real account or `RUSTY_SLACK_DEMO_DEVICES=1`. Everything else gets fakes, so a demo or test never raises a real prompt. `Recorder::fake` alone is not enough: the static `Recorder::permission` and `request_permission` still use the real backend in a window.
- Ask permission through the factory first, then start the device. A late "yes" never starts capture: check the recording id is still the one in Asking.
- One capture at a time in the whole app. One unsent recording per composer; both record buttons are disabled while it exists.
- **One invariant**, checked on every poll: if core has no active capture, or its message box is not shown, the device stops. Not shown: channel or workspace switch, a view or search covers it, New message pane, thread closed or covering the channel, sign-in screen, window closed, sleep, screen lock, fast user switching (`PowerEvent::SessionInactive`). Also not shown: window minimized, hidden or fully covered (`on_visibility(false)`, pending Casper), image viewer, large clip view. Other dialogs keep recording. The same check also runs from `on_visibility`, `on_close` and the power hook, because a closed window may get no poll.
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
| Crash or power loss | voice does not play (m4a is only playable once finalized): the entry comes back with its bin, documented | restored |
| Sign-out by the user | deleted; the confirm dialog says so | same |
| Session expired | stop, keep, hidden | hidden, back after sign-in |
| Message or thread root deleted | | kept; shown when its composer is shown |

`on_quit`, not `on_quit_cleanup`: Rune skips the cleanup hook on logout and shutdown.

Restore: any non-empty file, read off the UI thread; record buttons stay disabled until it is done. No playability check: a broken file fails in the player and has a bin. Recordings of a workspace that is not signed in stay hidden. One launch message, shown once that workspace's conversations are loaded, names the newest kept recording's conversation and "and N more".

Limits (proposed): 300 s; free space floor 50 MB voice, 500 MB video.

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

## Product questions (answered by Casper)

1. Voice is sent through the existing attach and upload path as an ordinary audio file, also on real accounts: **yes**. No off switch is built.
2. Unsent recordings are kept on disk after quit until sent or deleted, and a launch message names the conversation: **yes**.

Settled default: switching channel while recording stops and keeps the recording in that composer.

Smaller defaults (decide and report): Windows and Linux wait. Discard has no confirm. Sending and Failed reuse the pending strip's words and `card_button`. Attached files and text go with a recording in one message. Video is sent the same way as voice. Focus moving to the replacement button is shown at the live check.

Tests never open a device, a settings pane or the network: `FakeMicrophone`, the fake camera, fake permissions from the factory, temp dirs, mock server. Agents run headless. Demo snaps pick a state by driving the fake. Estimates are agent wall time; each task is one commit, tests first, under 100k tokens.

---

# Plan A: voice

Order: A1 and A2 in parallel (no shared files). Then A3a1, A3a2, A3b, A4a, A4b, A5a, A5b1, A5b2, A6 one after another (they share `ui/record.rs`, `ui/recorder.rs`, `state.rs`, `composer.rs`, `app/tests/record.rs`). Core paths are under `crates/core/src`, app paths under `crates/app`.

### [x] A1. Microphone plist string and entitlement (25 min plus Casper). Model: opus
Built and tested. **Still open: the live prompt check, Casper's**, after A3b: steps in docs/live-testing.md, "Voice recording". The record button is the trigger, so no throwaway call is needed.
Files: `packaging/macos/Info.plist.in`, new `packaging/macos/entitlements.plist`, `scripts/package`, `docs/release.md`, `app/tests/startup.rs`.
Interfaces: `NSMicrophoneUsageDescription` "Rusty Slack records voice and video clips you choose to send."; `com.apple.security.device.audio-input`. `--entitlements` on the Developer ID app line only (`"${sign[@]}" "$app"` in `scripts/package`), not the sign-in helper line or `slack-live` (`scripts/sign-live-tool`). The ad hoc line (`codesign --force --deep -s -`) gets the usage string only.
Tests: `the_plist_has_the_microphone_usage_string` (key and non-empty text); `only_the_app_signature_gets_the_microphone_entitlement` (the file names audio-input; the app line passes it, the helper line does not).
Acceptance: a real prompt naming Rusty Slack, seen by Casper in (a) the `scripts/run` bundle opened with `open -n` and (b) a Developer ID build from `scripts/package`. The trigger is the record button. Without the signing identity, (b) is reported as not done. Note whether the ad hoc and unsigned builds prompt at all (Rune warns they may be refused silently).

### [x] A2. State machine and recording files (60 min)
Files: `core/src/record.rs`, `record/store.rs`, tests beside them, `lib.rs` (`pub mod record`), `core/Cargo.toml`.
```rust
pub enum RecordKind { Voice, Video }
pub struct RecordTarget { pub team: String, pub composer: String }   // composer_key
pub enum Fault { Denied(RecordKind), Restricted(RecordKind), NoDevice(RecordKind), StartFailed(RecordKind), DiskFull }
pub enum RecordPhase { Asking, Recording, Finishing, Preview, Sending, Failed(String), Refused(Fault) }
pub enum RecordEvent { Started, Level(f32), Elapsed(f64), Stop, Discard, Refused(Fault), Hidden, Interrupted { duration: f64 }, Retry, Dismiss, Finished { duration: f64 }, Send, Sent, SendFailed(String), SignedOutByUser }
pub enum RecordEffect { StopCapture, CancelCapture, DeleteFiles, Announce(String), Note(String) }
pub struct Records;  // begin(target, kind, id: String) -> bool; step(id: &str, event) -> Vec<RecordEffect>; view(target) -> Option<RecordView>; active() -> Option<(&str, &RecordTarget)>
pub const MAX_RECORD_SECONDS: f64 = 300.0;
// Records::restore(entry); recorder_shown(..) -> bool; CaptureState (mirrors RecorderState) -> RecordEvent; card(Fault); can_record/can_send/can_schedule; launch_message(..)
pub struct RecordingStore { dir: PathBuf }
// create(target, kind, file_name) -> io::Result<Entry> (sidecar first); finish(id, duration, levels); delete(id); delete_team(team); restore() -> Vec<Entry>; free_bytes() -> Option<u64>
```
`RecordView`: phase, kind, time label, accessible labels, 32 live bars, preview bars (`clip::wave_bars`, which takes `u8`, so levels are stored as `u8`), note. `composer_key` is in `drafts.rs`. `free_bytes`: `libc::statvfs` under `cfg(unix)` (`libc` is under core's macOS target only; widen it to `cfg(unix)`), `None` elsewhere, which never refuses. It must build on Linux and Windows.
Tests (machine): `elapsed_at_the_cap_stops_and_keeps` (StopCapture, never DeleteFiles); `files_are_deleted_only_by_the_deletion_rule` (every event in every phase); `hidden_while_asking_cancels`; `hidden_while_recording_stops_and_keeps`; `a_late_answer_for_an_old_id_starts_nothing`; `a_second_capture_is_refused`; `a_composer_with_a_recording_takes_no_second_one`; `an_interruption_keeps_what_was_saved_with_its_text`; `a_failed_send_keeps_the_recording_and_retry_sends_again`; `dismiss_clears_a_refusal`; `live_bars_show_the_last_32_levels`; `retry_after_a_failed_start_begins_a_new_id`; `a_restored_entry_opens_in_preview`; `recorder_shown_is_false_for_each_hidden_case`; `capture_states_and_errors_map_to_events`.
Tests (store): `a_finished_recording_is_restored`; `an_unfinished_non_empty_file_is_restored`; `an_empty_file_and_its_sidecar_are_removed`; `the_sidecar_names_the_real_file` (`.wav` from a fake); `ids_are_unique`; `delete_removes_both_files`; `sign_out_removes_only_that_team`; `a_broken_sidecar_keeps_the_media_file`; `the_sidecar_holds_no_url_or_token`; `a_read_error_deletes_nothing`.
Acceptance: tests green; core has no Rune or device code.

### [x] A3a1. Record, stop, preview, discard with fakes (40 min)
Files: new `app/src/ui/record.rs` (panel), `ui/recorder.rs` (fake factory, poll), `ui/mod.rs`, `ui/composer.rs` (`bottom_row`: `composer-mic`), `ui/state.rs`, `ui/window.rs` (`poll`), `ui/icons.rs`, `ui/motion.rs` (`RECORD_TICK` 100 ms, not motion, like `CLIP_TICK`), new `tests/record.rs`.
```rust
trait MicCapture { fn file_ext(&self) -> &str; fn start(&self, path: &Path); fn stop(&self) -> Result<Recording, String>; fn cancel(&self); fn state(&self) -> RecorderState; fn elapsed(&self) -> f64; fn level(&self) -> f32; fn set_waker(&self, w: Waker); }
trait Devices { fn permission(&self, kind) -> MicPermission; fn request(&self, kind, done); fn open_settings(&self, kind); fn mic(&self, path: &Path) -> Box<dyn MicCapture>; }
```
The fake is `Recorder::to_file(path).fake(FakeMicrophone)`; it writes `.wav`. State and capture live on `State`, not `WsUi`. Poll with `tx.wake_after(RECORD_TICK)` only while capturing. `cancel()` deletes the file: never use it to keep.
Tests: `record_then_stop_shows_a_preview_with_its_length`; `discard_deletes_the_file`; `record_again_after_discard`; `asking_shows_only_the_bin`; `the_cap_stops_on_the_virtual_clock` (`FakeMicrophone::samples(8000, ..)` keeps the file small); `an_unplugged_microphone_keeps_the_recording` (`unplug_after`); `no_wake_is_armed_when_not_recording`.
Acceptance: demo snaps of recording and preview match mockup 2 and 3 in both themes.

### [x] A3a2. Cards, keyboard, menu and gates (30 min)
Files: `ui/record.rs`, `ui/composer.rs` (`can_send`, `can_schedule` in `build`), `ui/commands.rs` (`submit`), `ui/schedule_modal.rs` (`schedule_target`), `ui/pending_files.rs` (`open_upload_menu`), `ui/window.rs` (Esc), `tests/record.rs`, `tests/a11y.rs`.
Tests: `a_denied_microphone_shows_the_card_and_opens_settings`; `enter_does_not_send_while_recording`; `scheduling_is_off_while_a_recording_is_open`; `the_plus_menu_records_in_a_narrow_thread`; `esc_stops_and_never_discards`; `every_record_control_has_a_name`; `state_changes_are_announced_once`; `focus_moves_from_record_to_stop`; `video_controls_stay_disabled`; `without_recording_support_the_controls_are_disabled` (flag injected).
Acceptance: demo snap of refused matches mockup 5.

### [x] A3b. Device wiring (35 min). Model: opus
Built: the real devices and their gate are in `src/microphone.rs` (`tests/ui_boundary.rs` keeps the real calls there). A real account records into `<data dir>/recordings` (`State::set_devices`); restore is A4b's. `tests/record.rs` is now `tests/record/main.rs` with `devices.rs` beside it: the later tasks' tests go there, by topic.
Files: `ui/recorder.rs` (real `Devices`), `main.rs` (install the factory), `app/tests/record.rs`.
`rune::Recorder` writing `.m4a`; `set_waker` so `poll` hears an interruption; `Recorder::permission`, `request_permission` (answer comes back through `State::wake`, `ui/intake.rs`) and `privacy::open_system_settings` inside the real factory only. Real also needs `lifecycle`-style gating as in `tray::sink_for`.
Tests: `agents_headless_and_demo_get_fake_devices` (each condition of the factory); `a_late_yes_after_the_bin_never_starts_capture` (fake answers on demand); `a_start_that_fails_says_couldnt_start_and_leaves_no_files`.
Acceptance: the factory test is green; no real backend call exists outside the real factory. Real capture is judged at A6.

### [x] A4a. Stop rules (45 min). Model: opus
Built: one rule, `State::check_capture`, which the poll and every hook run. Besides core's flags the poll looks at the window every tick: a card with its dot and its Stop both covered or not drawn for 5 ticks stops the recording. So a dialog keeps recording only while it leaves one of them in sight: the channel browser, and Preferences and the search menu in a small window, stop it. Tests: `tests/record/stops.rs`.
Files: `ui/recorder.rs` (`check_capture`, which only calls core's `recorder_shown`), `ui/background.rs` (`on_close`, `on_quit`), `ui/window.rs` (`poll`, `on_visibility`), `ui/mod.rs` (export `on_power`), `src/main.rs` (`.on_power`, new), `tests/record.rs`.
`on_quit` calls `stop()` directly, then `remove_demo_media`. `on_power` stops on `WillSleep`, `ScreenLocked`, `SessionInactive`. A dialog is `modal_kinds` (`ui/commands.rs`); the viewer and large clip view count as covering.
Surfaces new on main (GIF picker, #119), measured headless in the channel composer:
- The picker (Emoji and GIFs tabs, 361 x 518 px) opens over the recorder. From "+" it hides the dot, time, bars, bin and Stop; from the smiley Stop, the bin and most of the bars. It breaks "never on without a visible recorder". Default: a picker opened from the recording's own composer (`Target::Composer`) counts as covering, with a new flag in core's `ScreenFlags`: stop and keep. Cost: inserting an emoji ends the recording. Other popovers still keep it.
- `/gif` cannot run while recording (Send is blocked), but its answer (`take_gif_open`) can open the picker just after a recording started: same rule.
- The "+" menu hides the dot and the time but not Stop: it keeps recording. GIFs waiting in the strip and the sidebar folds hide nothing.
Test for it: `the_composers_picker_stops_and_keeps`.
Tests: `channel_switch_stops_and_keeps`; `workspace_switch_stops_and_keeps`; `closing_the_thread_stops_and_keeps`; `a_view_or_search_stops_and_keeps`; `the_new_message_pane_stops_and_keeps`; `the_sign_in_screen_stops_and_keeps`; `closing_the_window_stops_and_keeps`; `sleep_lock_and_user_switch_stop_and_keep`; `a_dialog_on_top_keeps_recording`; `a_hidden_window_stops_and_keeps` (`on_visibility(false)`); `the_image_viewer_stops_and_keeps`; `a_capture_core_no_longer_knows_is_stopped`; `quit_finalizes_the_file_before_demo_media_goes`.
Acceptance: every row of the "not shown" list has a test.

### [x] A4b. Restore and sign-out (45 min). Model: opus
Built: `ui/recorder/kept.rs` (restore, launch message, deletes, sign-out) and core's `record/notice.rs` (its texts). Tests: `tests/record/kept.rs`.
- Nothing reliable stops a second copy of the app (`open -n` starts one), so restore leaves alone an unfinished recording made by another live process in the last 10 minutes.
- A delete that fails puts the recording back in its composer and says so. A sign-out that cannot delete asks once more, then signs out and keeps the files.
- The bin takes no second click of a double click: after Stop, or after the bin of the composer's previous recording, it sits under the pointer.
- The launch message names the newest recording, waits until the signed-in workspaces have loaded, and leaves out those that are not signed in. They are named after sign-in.
Files: `ui/recorder.rs` (restore, launch message), `ui/workspaces.rs` (`sign_out_confirmed`), `ui/modal.rs` (`sign_out_confirm` text), `ui/state.rs` (`State::launch` gives the real `<data dir>/recordings`; tests inject a temp dir; demo uses a dir inside core's demo `media_dir()` in `demo/clips.rs`, to be exposed), `tests/record.rs`.
Sign-out order: cancel or stop capture, delete the team's files, then send `Command::SignOut`. Delete on the user's sign-out only, not from rail removal in general (`remove_workspace` also runs for `NoSession`, `put_core` also replaces a workspace).
Tests: `a_restart_shows_the_preview_again`; `restore_runs_off_the_ui_thread`; `a_broken_file_shows_and_can_be_removed`; `one_launch_message_names_the_conversation`; `low_disk_refuses_to_start`; `sign_out_by_the_user_deletes_that_teams_recordings`; `an_expired_session_keeps_them_and_sign_in_shows_them_again`; `a_signed_out_workspaces_recordings_stay_hidden`; `recording_is_off_until_restore_is_done`.

### [x] A5a. Play the preview (45 min)
Files: `ui/clip_player.rs`, `ui/clips.rs`, `ui/record.rs`, `tests/record.rs`. The player is keyed by a message: `struct At { team, pane, key: ClipKey }` and `gone()` in `clip_player.rs` stops any clip whose message is not listed. Change to `enum ClipSource { Message(ClipKey), Recording(String) }`; a recording skips `LoadClip`/`CancelClip`, starts at once from its path, and is gone only when deleted or its composer is hidden. Extract `Clip::play_button` and `Clip::waveform` (`clips.rs`) so the preview card uses them without a `MessageRow`. `platform_player` already plays a local path. No speed button. Tests reuse `tests/clip_rig`.
Tests: `the_preview_plays_the_local_file_without_a_load`; `focus_moves_from_stop_to_play`; `discard_frees_the_player_before_the_file_goes`; `starting_a_message_clip_pauses_the_preview`; `channel_switch_stops_preview_playback`; `a_file_that_cannot_play_can_still_be_removed`; existing clip tests unchanged.
Built: `ClipSource` and `clips::Transport`; the players' types are in `clip_player/backend.rs`, the devices in `recorder/devices.rs`. Nothing plays while the microphone is on (play controls disabled), and starting to record pauses a clip. Playback stops when the preview's composer is hidden (`State::check_playback`). A restored recording without a length shows 0:00 until its player told. Tests: `tests/record/play.rs`.

### [x] A5b1. Send as a file, core (35 min). Model: opus
Built. The contract differs from the text below:
- `Command::SendRecording { id, key, path, doc, broadcast }`. No name: core sends "Audio clip" with the recording's time. Retry is the same command with the same id.
- `ViewState.recordings_sent`: `RecordingOutcome { seq, id, key, result: Result<(), String>, text: Option<Doc> }`, at most one per recording. The app handles each new `seq` once, puts `text` back into composer `key`, then calls `Core::recordings_seen(seq)`.
- `Command::DiscardRecording { id }` instead of `RemovePending`, since the hidden file has no id in the app.
- Slack's answer lost: core looks for the message before it says sent, and a retry looks before it posts. What it knows of an unclear send is lost on a quit.
Files: `sync/command.rs`, new `sync/recording.rs`, `sync/uploads.rs` (`send`, `advance`), `sync/serve.rs` (dispatch), `sync/mod.rs` (`ViewState`), `uploads.rs` (`PendingFile`, strip view), `demo/uploads.rs`, tests.
`Command::SendRecording { key, id, path, name, out, broadcast }` adds a `PendingFile` hidden from the strip and uses the existing pending send. Nothing uploads before Send. `ViewState.recordings_sent` (seq, id, ok) reports every outcome, including each case core drops today. A failed pending file is kept with its share state and reused by Retry; other attachments return to the strip.
Since #119 a message carries GIFs or files, not both (`uploads::MIXED`), and a recording is a file. Default: with GIFs in the strip `SendRecording` answers failed with that text, and the recording and the GIFs both stay. Test: `a_recording_next_to_gifs_is_refused_and_kept`.
Tests (mock server): `a_recording_uploads_only_on_send`; `a_failed_upload_keeps_the_text_and_leaves_no_strip_item`; `retry_reuses_the_upload_and_never_posts_twice`; `every_refused_send_reports_failed`; `a_second_send_while_one_runs_keeps_the_recording`; `a_reply_also_sent_to_channel_reports_sent_only_when_shared`.

### [ ] A5b2. Send as a file, app (25 min)
Files: `ui/composer.rs`, `ui/commands.rs` (`submit`), `ui/intake.rs` (read outcomes), `ui/recorder.rs`, `tests/record.rs`.
`submit` sends a recording with empty text; a leading `/` goes as text. Only success deletes the files. Discard after a failure also sends `DiscardRecording`. Outcomes and text: see A5b1, Built.
Tests: `enter_sends_a_recording_without_text`; `success_reports_sent_then_the_files_are_deleted`; `a_failed_send_shows_retry_and_keeps_the_file`; `quit_during_send_restores_the_preview`; `a_replaced_core_returns_sending_to_preview`.

### [ ] A6. Close and land voice (30 min plus Casper)
docs/motion.md, docs/decisions.md (recordings kept until removed or sent; voice sent as an audio file; a crash leaves voice unplayable), README, `docs/platforms.md`, snaps of every voice state in both themes, footprint before, during and after a fake recording, follow-up issues (Windows and Linux). Review, live check, then rebase, `scripts/gate full`, fast-forward main, push. Delete Plan A from this file.

Live check (Casper, once). Launch through LaunchServices, or the prompt and grant belong to the terminal: `open -n "target/debug/Rusty Slack.app"` (after `scripts/run` has built the bundle; demo: add `--env RUSTY_SLACK_DEMO=1 --env RUSTY_SLACK_DEMO_DEVICES=1`).
1. Record: the prompt names Rusty Slack; bars follow your voice; the preview sounds right.
2. Refuse once (`tccutil reset Microphone <APP_ID of that build>`), then allow in System Settings. Note whether a restart is needed.
3. Start a call in another app and record. Connect headphones while recording: the interruption text shows.
4. Minimize while recording: it stops and is there when you return. Close the lid while recording, open: the recording is there.
5. Real account: record, quit, reopen: it is there (demo recordings do not survive a quit). Send one to your self-DM.
6. Judge motion, focus moves, Sending and Failed looks, and the narrow thread.
The agent measures memory during 1 with `footprint rusty-slack`.

---

# Plan B: video

Order: B1 can run beside Plan A once A2 is committed (both change `Cargo.lock`). Then B2, the picture, B3, B4 one after another. B3 and B4 also need Plan A on main (they share `ui/recorder.rs`, `ui/record.rs`, `main.rs`, `app/tests/record.rs`).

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

Not part of either plan. Steps, with Casper:
1. He records one voice and one video clip with the official client in his self-DM. An agent reads `slack-live call files.info`: subtype, mimetype, `duration_ms`, waveform.
2. `slack-live self files.upload` of a test `.m4a` and `.mov`: do they show as clips?
3. If not: extend `slack-live` with the web-only `files.getUploadURL` and `subtype` (rebuild, one Keychain prompt), then add it to slack-api (response key `file`, unverified). A web-only method is Casper's call. Video may need a `.mov` to `.mp4` remux.
4. Switch the send to the clip form, then check one of each on Casper's phone.
