# Clips: play video and audio inside the app (#105)

Goal: press play on a video, voice clip or audio file in a message and it plays right there.

## Scope

In: mp4 and mov video, Slack voice clips (aac, m4a), mp3 and other audio the platform plays, in the message list and the thread pane (`files::files`, one call site); the large view.
Out: transcripts, picture in picture, HLS streaming, live captions, playing pending uploads, the Files view and search results (they keep Download and Open).

Approved look: commit 8e1e011 (worktree `clips-mockup`, `crates/app/src/ui/clips.rs`). Sizes and colours come from it, the structure does not.

## Design

- Our own client downloads the clip on play, into the team's media folder. Rune plays the local file: `Player::file` for video (it starts muted, so unmute), `Player::audio` for sound only. Never a URL and never headers to Rune.
- Core decides: what is a clip, which URL, the waveform bars, the time labels, the next speed, whether the playing clip is still shown. The app holds the player and draws.
- The app has at most one player, in `State`, across all workspaces.

## Tasks

### [x] 1. A file knows it is a clip (slack-api, store, core)

- `slack_api::File` gets optional `subtype, mp4, mp4_low, aac, duration_ms, audio_wave_samples, thumb_video, thumb_video_w, thumb_video_h`. A field with an unexpected type or shape must not fail the message: it reads as absent (new lenient string and list readers beside the number one).
- `FileRecord` stores what is needed as serde defaults. Bump the store `VERSION` to 20 so cached rows are fetched again.
- New `crates/core/src/clip.rs`: `ClipRow { kind: ClipKind::{Video, Audio}, duration: Option<f64>, wave: Option<Vec<u8>>, poster: Option<ImagePreview> , size }`, `FileRow.clip: Option<ClipRow>`. The clip's URL stays out of view data, like other file URLs.
- URL choice: video `mp4`, else `mp4_low`, else the plain file URL. Audio `aac`, else the plain file URL. The kind comes from subtype, then mimetype, then filetype.
- Pure helpers: `time_label(seconds)` (0:12, 1:02:03), `wave_bars(samples, n)` (peaks per bar, scaled to the loudest), `next_speed(speed)` (1, 1.5, 2, 1).
- `image_fold` counts no clips. A clip never opens in the picture viewer as an image.
- Tests: `every_clip_field_is_optional`, `odd_clip_field_types_do_not_drop_the_message`, `video_url_falls_back`, `audio_url_falls_back`, `clip_kind_from_subtype_then_mimetype`, `videos_do_not_count_as_images_in_a_fold`, `wave_bars_keep_peaks_and_handle_none_or_empty`, `time_label_formats`, `an_image_or_pdf_is_no_clip`.

### [x] 2. Load a clip to disk (core). Model: opus

- `Command::LoadClip(ClipKey)` and `Command::CancelClip(ClipKey)`, `ClipKey { channel, ts, file_id }` (the file is looked up like a download's); `ViewState.clip_load: Option<ClipLoad { key, state: ClipLoadState::{Loading, Ready(PathBuf), Failed, TooLarge} }>`. One at a time: loading another cancels the first. `CancelClip` also unpins a ready clip and clears the state.
- It uses `download_media` with `allow_html: false` into the team media folder: a `.part` file, then a rename to `<sha256 of key>.<ext>`. `<ext>` comes from a fixed list in core (mp4, mov, m4a, mp3, aac, wav, and so on), never from text the server sent.
- Each download gets a unique part name and a `PartGuard`, as in `download.rs`. Old parts are deleted when the cache opens.
- It shares the disk cache's 300 MiB cap. A trim removes unpinned clips first (oldest first), then pictures. The ready clip is pinned: a trim never removes it. Playing touches the file. A clip over the cap is `TooLarge`, before the download when the size is known. A cached clip plays without the network.
- Closed at sign-out like the rest: no file appears after the folder is deleted. The download task is aborted at sign-out, the final rename happens under the cache's read lock after rechecking `closed`, and the folder is never recreated after `close`. Cancelling removes the part.
- Demo: a small mp4 (moving picture and sound, under 100 KB), an m4a voice clip and an mp3, 8 to 15 s each, in core's demo content, made by a script kept in the repo or generated in code. One file the platform cannot play. Demo messages for them in a demo channel and one in a thread, with waveform, poster and duration. The demo has one temp folder per process with a subfolder per workspace, removed on quit.
- Tests (mock server, temp dirs): `load_clip_downloads_once_then_plays_from_disk`, `loading_another_clip_cancels_the_first`, `cancel_removes_the_part_file`, `a_trim_spares_the_pinned_clip`, `clip_over_the_cap_is_too_large`, `sign_out_removes_clips_and_writes_none_after`, `a_sign_in_page_is_no_clip`, `extension_comes_from_the_fixed_list`.

### [x] 3. Play in the message (app)

- `ui/clip_player.rs`: the one `Playing { team, pane, file, player: Option<Player>, .. }` in `State`, with `play, pause, toggle, seek, set_speed, toggle_sound, stop`. `ui/clips.rs`: drawing.
- `Playing` holds the player behind a small trait with a fake for the state tests, so they pass on CI without GStreamer. Tests and snaps that decode run on macOS only.
- `stop` pauses first, then drops: a fading element can still hold a clone. The video is drawn in one place at a time.
- Rune advances a video's state only while an element draws it. While the playing video is scrolled away, its position is estimated from the clock and the rate, and it stops at its duration.
- Video: a picture's size, name and fold caret, poster, big play button; the control bar with play or pause, time, position, sound, open large (disabled until task 4). Voice: card with waveform, time, speed. Other audio: name and position bar. Loading ring (static in this task). `Can't play this here` with Download and Open.
- Starting another clip pauses the first: its player is freed and only its position and speed are kept, so play resumes there. A clip that ended goes back to its start and frees its player.
- Position redraw: a wake every `CLIP_TICK` (token in `motion.rs`), armed only while playing.
- Stop and free on: channel switch, opening a view that replaces the channel, workspace switch or removal, thread closing (when it plays in the thread), the message deleted or its file removed, sign-out, window closed to the tray, quit. A load still running is cancelled by the same events and never starts sound afterwards.
- Click and drag on the position bar and waveform seek; Left and Right on a focused bar seek 5 s. Space and Enter work every button. Each control has a role, a name in words ("Play bench-run.mp4", "Position, 0:12 of 1:04") and a tooltip where it is an icon.
- Tests: `nothing_loads_before_play`, `starting_another_clip_pauses_the_first`, `channel_switch_stops_and_frees`, `workspace_switch_stops`, `closing_the_thread_stops_its_clip`, `deleting_the_message_stops`, `sign_out_stops`, `closing_the_window_stops`, `a_load_that_ends_after_a_switch_stays_silent`, `no_wake_is_armed_when_paused_or_ended`, `an_undrawn_video_ends_at_its_duration`, `a_failed_player_shows_cant_play`, `seek_by_key_and_click`, `every_control_has_a_name`.

### [x] 4. The large view and motion (app)

- `ImageViewer::open` takes pictures only (`full()` needs an `image/` type): a core constructor for clips, sized from the poster, then the player's natural size, then 16:9. Zoom and pan are off; a click on the video plays or pauses.
- Focus goes to Play on opening and back to the inline Open large button on closing. Space on the layer plays or pauses only when no other button has focus.
- Open large uses the picture viewer (same flight, header and close) with the one bar of the mockup in place of rotate and zoom. The same player moves over: position, sound, speed and play state continue, both ways. Space plays and pauses there. A channel or workspace switch, or the message going, closes a clip's large view.
- The bar fades out over `SHORT` while it plays and the pointer is elsewhere; it shows when paused, on hover, when a control in it has keyboard focus, and always when the pointer cannot hover. Same in the large view, where the hover group is the video and bar, not the whole layer. A hidden bar takes no clicks.
- The loading ring spins (`LoopSpec::rotation`, period in `motion.rs`, `rotation(` added to what `motion_rules.rs` checks), only while loading. Reduce Motion: still ring; fades keep their duration (docs/motion.md).
- docs/motion.md gets the clip rules and tokens.
- Tests: `large_view_keeps_position_and_play_state`, `closing_large_continues_inline`, `controls_hide_only_while_playing_without_pointer_or_focus`, `the_ring_animates_only_while_loading`, `switching_channel_closes_the_large_clip`.

### [x] 5. Docs and footprint

- GStreamer as optional on Linux in docs/platforms.md, docs/release.md and the README's Linux line. README features line for clips. docs/decisions.md: one line (clips are downloaded on play into the media cache and played from disk).
- Footprint: headless runs create no native player and agents may not open a window. Measure a real `AVPlayer` through Rune outside the app if playback can be enabled without a window (scratchpad harness: before, playing, after, and 10 rounds of play and stop), and the app headless before and after. The windowed app is measured in the live session, with a command written down for it.
- Snaps of every state, both themes, against the mockup pictures.

#### Footprint, measured without a window (MiB, phys_footprint, muted)

A scratch harness with a real `AVPlayer` through `rune-media-av` (`enable_playback`, same rev), three runs. It leaves out the app, the window, the upload of video frames to the GPU and the decoder's helper processes.

| Clip | Before | Playing | Dropped | 100 rounds of play and drop |
|---|---|---|---|---|
| video (mp4) | 2.0 | 11.3 to 11.4 | 10.8 to 10.9 | flat, 11.2 |
| voice (m4a) | 2.0 | 10.0 | 9.5 to 9.6 | grows about 0.1 a round, 20.4 |
| mp3 | 2.0 | 9.7 to 9.8 | 9.3 to 9.4 | not run |

The audio growth is Rune's: one `AVPlayerItem` and `FigPlayer` stay alive per dropped audio player (`heap`; `leaks` reports none), and a bare `AVPlayer` loop on the same file stays flat.

The app headless with the demo (release, `--features snap`, peak of a 13 s scripted snap, three runs; headless decodes frames without a player): no clip 175 to 176, video to its end 186 to 194, video paused at 3 s 180 to 208, voice to its end 190 to 193.

#### Footprint in the window (live session)

1. Quit any other Rusty Slack. Run `/Users/casper/Developer/rusty-slack/.claude/worktrees/clips/scripts/run --demo`, open #help-desk, wait 10 s.
2. In a second terminal: `footprint rusty-slack` (or `vmmap -summary $(pgrep -x rusty-slack) | grep 'Physical footprint'`). This is "before".
3. Play bench-run.mp4 and measure while it plays. Switch channel, wait 10 s, measure ("after"). Three times.
4. The same with the voice clip.
5. Play and switch away 10 times each, then measure again: growth against step 3.

### [ ] 6. Close: delete this file in the last commit of the branch.

## Rulings and defaults

1. Clips over 300 MiB do not play; they show "Can't play this here" with Download and Open. Cost: raise one constant.
2. A download that fails (network) puts the clip back to its start and shows a toast; "Can't play this here" is for files that cannot play.
3. A paused clip that lost its player to another shows its poster again, not its last frame. Cost: a frame grab.
4. Scrolling the message away does not stop the sound. Minimising neither; closing the window does.
5. Speed is per clip and lasts until the channel changes.
6. Two panes showing the same file: only the pane where play was pressed plays.
7. Clips share the media cache's 300 MiB instead of getting their own budget. Cost: one very large clip can push pictures out, which are then fetched again. A second constant changes it.
8. Small details not listed here: decide yourself, and say so in the report.

## UI task check

- User goal: hear or see a clip without leaving the conversation.
- States: idle, loading (ring), playing, paused, ended (back to idle), can't play, large. No waveform: position bar. No poster: plain dark box of 16:9. No duration: hidden until the player knows it. Narrow thread pane: as mockup pictures 7.
- Shared components: `clickable`, the file title row with fold caret, the viewer, toast, tooltips. New: the clip bar, the waveform, the ring.
- Casper judges live: bar fade, ring, opening large, and sound.

## Open questions

None. For the live session: footprint in the windowed app, sound, which fields real clips carry, and which URL answers with the cookie.
