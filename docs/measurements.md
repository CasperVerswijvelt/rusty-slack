# Measurements

The figures in the README's comparison with Slack desktop.

| | Rusty Slack | Slack desktop |
|---|---|---|
| App size on disk | 51 MB app (both binaries, release bundle) | 312 MB (`Slack.app`) |
| Memory | 189 MB peak at start (demo data, headless) | 674 MB across 7 processes, normal use |
| Startup | 112 ms to first frame (headless demo, no cache) | Loads the web app |

Measured on Apple silicon Macs: an M3, and an M2 Pro for the 189 MB. Sizes come from `du -sh` and a release build. Slack's memory is the summed RSS of its running processes (`ps -axo rss,comm`). Ours is the peak RSS (`/usr/bin/time -l`) of a headless demo snapshot run, so it covers startup and one drawn frame, not a long session. Our other numbers are from a release build on the M3 (24 GB), demo data, headless, median of 3: peak RSS after 20 channel opens (181.0 MB on 2026-12-22, not measured again), and time to first frame with no cache (111.5 ms). Start from a filled cache (`crates/app/examples/first_frame.rs`, same Mac, median of 5) takes 52 ms to the first frame with the sidebar rows, of which 4 ms loads the cache. The clock starts with Rune's headless run, so process launch and app setup are not in it. The cache is invented: 200 channels, 80 DMs, 20 group DMs, 3,000 users and 100,000 messages in 26 MB, just written, so the disk cache is warm. That frame has no messages yet: the open conversation is read only after the session comes from the Keychain, and neither the Keychain nor a real account's cache is part of the measurement. The peak RSS at start was measured again on 2026-12-25, on an M2 Pro with 32 GB, with `--settle`, median of 7 (`ca31e32e`): 189 MB (1 MB is 1,000,000 bytes), against 182 MB for the 2026-12-22 code (`e5863af5`) run alternately with it. It was 206 MB before the demo's Activity, Later and Threads stopped reading every message of a channel. That cut is in the demo's own feeds, so a signed-in start does not gain from it. The two memory numbers are not like for like.

## Speed and memory over time

2026-12-25. "12-22" is `e5863af5`, "before" is `249f3aca` (an earlier run with the same benches), "after" is `6058fd5a`: the speed work from `249f3aca` on, with main merged. Apple M2 Pro, 32 GB, release, demo or invented data, headless, median of 3. Other builds ran on the Mac (load 4 to 19), so read differences under about 30% as noise. "ui" is UI thread CPU, "proc" the whole process.

| Measurement (ms unless said) | 12-22 | before | after |
|---|---|---|---|
| One event, #firehose open, ui | 3 to 7 | 107 to 375 | 5 to 10 |
| 100 events at once, ui | 15 | 1634 | 16 |
| 100 events 10 ms apart, ui / p99 frame (12-22 and after: two side by side runs) | 309, 291 / 12, 9 | 2380 / 564 | 357, 345 / 11, 12 |
| Live demo, 20 s, proc | 57 | 1200 | 62 |
| Search Enter / close, ui | 19 / 17 | 265 / 134 | 35 / 14 |
| Emoji picker first / second open, first frame | 15 / 13 | 317 / 21 | 22 / 11 |
| Longest UI update after the first frame | 6 | 3144 | 4 |
| First frame, demo | 157 | | 135 |
| First frame from a filled cache (`first_frame`, median of 15) | | | 56 (cache 6) |
| Channel switch, first frame | 26 | | 30 |
| Typing, per key, #firehose / #design | 2.8 / 3.9 | | 3.1 / 4.0 |
| Scroll p50 / p95, #firehose | 0.4 / 2.6 | | 0.5 / 1.5 |
| Scroll p50 / p95, #design | 0.3 / 5.1 | | 0.4 / 0.8 |
| Demo start, proc | 261 | | 439 (298 with an empty temp folder) |
| Idle, 20 s still: frames / proc | 0 / 2 | | 0 / 3 |
| Footprint, start / after 20 conversations (MB) | 66 / 82 | | 72 to 111 / 50 to 99 |
| Live heap, start / after 20 conversations (MB) | 41 / 33 | | 46 / 37 |
| Peak RSS of the app, one snapshot (MB; after: `ca31e32e`, median of 7) | 182 | | 189 |
| Read a cached thread, channel of 50,000 messages, CPU | | 4 to 8 | 0.02 |
| Store a fetched thread, same channel, CPU | | 4 to 5 | 0.24 to 0.27 |

The two thread rows compare `6ab4ac6f` with the thread index (`messages_thread`), in a cache of 100,000 messages, a tenth of them replies. The index costs 0.43 MB on a 24 MB file, and 8 to 9 ms once, at the first open of a cache without it (measured with a warm disk cache). Storing 100 messages takes 0.5 to 0.6 ms with or without it.

Core CPU per event, at 500 channels and 3,000 users (M) and 5,000 and 30,000 (L):

| M / L (ms) | 12-22 | before | after |
|---|---|---|---|
| Publish after a message in the open channel | 2.5 / 54 | 3.11 / 45.1 | 0.45 / 4.5 |
| Publish with nothing changed | 0.25 / 3.6 | 0.44 / 4.22 | 0.40 / 4.2 |
| Keystroke in @ autocomplete | 1.4 / 22 | | 1.4 / 19 |
| Read cursor pass of a full sync | | 0.38 / 30.8 | under 0.01 / 0.02 |
| Handling a message | 0.55 / 1.4 | 0.49 / 0.87 | 0.32 / 0.70 |
| Publish after one user's status changed | | 7.5 / 96 | 0.52 / 5.4 |
| Publish after one user's name changed | | 8.3 / 185 | 0.54 / 5.8 |
| Handling a changed user | | 1.0 / 18 | 0.23 / 0.35 |

The three changed user rows compare `8fa9bd7c` (before) with `f77c84a8` (after).

## Third pass

2026-12-26 and 27. Apple M2 Pro, 32 GB, release, demo, headless, load 2 to 22. "Instructions" are instructions retired, which load hardly moves. "UI ms" is UI thread CPU.

### Accessibility part 2

12 rounds, the builds interleaved.

| Step | Instructions per action | UI ms |
|---|---|---|
| 1, `2c0d5533` to `ca1ef299` | about +2 to 4% on most (start and a few fell) | no change that repeats |
| 2, `9077e611` to `8c1b4fb6` | no change | no change that repeats |

The 3 to 27% seen before was noise. The cost stays: the names are the feature.

### No extra view run after a mount (`c0171253`)

12 interleaved rounds, load 4 to 14. Million instructions, median.

| Open | First frame, before | after | Whole open, before | after |
|---|---|---|---|---|
| Emoji picker, first | 226 | 182 | 597 | 575 |
| Emoji picker, first in a new window | 216 | 174 | 587 | 566 |
| Emoji picker, later | 124 | 100 | 485 | 469 |
| Thread, first | 159 | 142 | 347 | 330 |

A later thread open is the same (108 and 274). UI ms are too noisy to claim a change.

### What a user feels

`ff6850d0` (before the change above), 12 rounds (24 for picker, search and Preferences), load 2 to 17. The slowest frame of the action in ms, unless said.

| Action | Median | Best round |
|---|---|---|
| Start, first frame done | 141 | 116 |
| Start, slowest frame after it | 9.0 | 5.7 |
| Switch to #firehose, first time | 12.4 | 8.7 |
| Switch to #design, first time | 15.9 | 8.9 |
| Open a thread / close it | 22.9 / 13.5 | 13.8 / 9.3 |
| Typing in #firehose, per key, median / p99 | 6.1 / 12.1 | 5.0 / 8.7 |
| Typing in #design, per key, median / p99 | 4.2 / 9.5 | 1.6 / 2.5 |
| Scroll #firehose, p50 / p95 | 0.6 / 3.5 | 0.5 / 1.0 |
| Scroll #design, p50 / p95 | 0.4 / 2.5 | 0.4 / 0.8 |
| Search open / Enter | 10.1 / 9.7 | 5.6 / 4.9 |
| Emoji picker open | 25.4 | 13.2 |
| Preferences open | 10.3 | 6.9 |

### Memory

Rune trims its pools in the app every 30 s and at rest. Headless runs do neither, so the trim was called by hand here. MB of footprint / live heap.

| #firehose, 10,000 rows loaded | Footprint | Live heap |
|---|---|---|
| Scrolled far back | 114 | 97 |
| After leaving | 127 | 81 |
| After the trim | 82 | 29 |
| At rest | 82 | 22 |

Two more rounds rest at 93 and 100 MB of footprint, live heap 23. 48 MB of what stayed after leaving was Rune's element pool. Trimmed while still far back: 80 / 45.

| Long session (3 cycles of channels, scrollback, thread, search, viewer) | Footprint | Live heap |
|---|---|---|
| Start | 85 | 47 |
| Cycle 1 / 2 / 3 | 121 / 129 / 135 (peak 142) | 70 / 105 / 114 |
| After the trim | 92 | 53 |
| GIF picker | 93 | 70 |
| Video in the viewer | 101 | 64 |
| Video closed, trimmed | 101 | 50 |
| Window closed | 101 | 45 |

Over 8 cycles without the trim it levels off: live heap 112 from cycle 3 on, footprint 132 from cycle 6 on.

### Idle

Frames, 60 s of the headless runtime:

| State | Frames |
|---|---|
| Still, animation scrolled away, window hidden, closed to the tray | 0 |
| Animated emoji in view | 750 |
| GIF in view | 999 |

The app, 30 s each (no package idle wakeups in any):

| State | CPU ms | Interrupt wakeups |
|---|---|---|
| Still | 0.5 to 1.1 | 10 to 25 |
| #firehose, just opened | 31 | 57 |
| Animated emoji in view | 446 (1.5% of a core) | 190 |
| GIF in view | 518 (1.7%) | 211 |

## A large workspace

2026-12-27, `31039f04` plus the S1 benches. Apple M2 Pro, 32 GB, release, demo data, headless, load 4 to 14, so read differences under about 30% as noise. CPU ms on the measuring thread; painting on the GPU is not in it.

| Size | Joined | Unread | Custom emoji | Users | Channel browser |
|---|---|---|---|---|---|
| real | 2,000 | 200 | 5,000 | 3,000 | 20,000 |
| XL | 20,000 | 1,000 | 5,000 | 50,000 | 20,000 (28,000 in the app) |

Limits: 16 ms per key, event or frame, 100 ms for opening something.

### Core

| What | real | XL | Passes (real / XL) | Cause |
|---|---|---|---|---|
| Load the cache at start (with 100 rows and the first view) | 7 (10) | 107 (143) | yes / no | A |
| Apply a full sync, with its publishes (source answers alone) | 8.5 (1.6) | 78 (17) | yes / no | B |
| Publish, nothing changed | 1.7 | 24 | yes / no | B |
| One message, open or other channel: handle + publish | 2.2 | 23 | yes / no | B |
| Presence, typing, user status or name: publish | 1.9 to 2.1 | 22 to 28 | yes / no | B |
| Read mark, click to publish | 1.7 | 24 | yes / no | B |
| Reaction: handle + publish | 2.2 | 24 | yes / no | B |
| 100 events queued, one publish | 41 | 129 | no / no | B, and applying the 100 |
| DMs open / People open: publish | 3.4 / 3.5 | 43 / 74 | yes / no | B, C |
| Open a cached channel | 3.6 | 65 | yes / yes | |
| `@` keystroke | 0.9 to 1.5 | 15 to 33 | yes / no | D |
| `#` / `:` keystroke | 0.3 / 0.9 | 2.7 / 0.9 | yes / yes | |
| Cmd+K: items, then results per keystroke | 0.1, 0.4 to 1.4 | 1.8, 4 to 15 | yes / yes | |
| Search box menu, per keystroke | 2.3 | 26 | yes / no | E |
| Emoji set changed: apply, then publish | 0.6, 10.5 | 0.6, 67 | yes / no | F |
| Unreads: choose the groups | 1.8, now 1.3 | 39, now 15 | yes / yes | G |
| Unreads: first publish with rows / while open | 2.4 / 1.8 | 28 / 24 | yes / no | B |
| Channel browser rows of 20,000: open / key | 3.8 / 3.9 | 4.5 / 4.6 | yes / yes | |
| Live heap: loaded model / with one view (MB) | 5.1 / 8.2 | 61 / 89 | no limit | |

Causes, from `sample` of the XL run (share of the named operation):

- A: `load_cache` (`core/src/sync/launch.rs:561`). Reading users from SQLite (`store/src/lib.rs:513` and `users`) 32%, `Owners::add` (`core/src/model/owners.rs:25`) 27%.
- B: `Model::view` (`core/src/model/view.rs:8`) is 91% of a publish. `view_sidebar::sidebar` (`view_sidebar.rs:174`, called at `model/view.rs:67`) is 65% of the publish: `channel_row` for every conversation (`view_sidebar.rs:379`) 37%, the two sorts in `section` (`view_sidebar.rs:268`) 25%.
- C: `build_view` (`views/build.rs:291`) 59% of the People publish, the sidebar 23%.
- D: `autocomplete::people::entries` (`autocomplete/people.rs:97`) 88%: it builds an entry for every match before ranking.
- E: `jump_results` (`jump.rs:80`) 77%, nearly all `fuzzy` (`jump.rs:140`, 74%); `search_menu.rs:143` calls it, also through `search_hints` (`search_ui.rs:216`).
- F: `ac_data` rebuilt (`model/ac.rs:199`) 38% and dropping the old one 17%; the sidebar 26%; dropping the old `ViewState` 20%.
- G: `views/unreads.rs:204` finds each unread conversation's place with a linear scan of the sidebar order (`at`, sorted at line 216): about 51%. Building that order with `sidebar()` (line 199): 43%. The linear scan is gone since.

### App

The frame with core's update in it. "before" builds every sidebar row, "with 25 rows" is its split: the same XL users, emoji and browser with the demo's own sidebar. "after" builds only the rows near what shows (`app/src/ui/sidebar_window.rs`): `1ef07cad` plus that change, ranges over two runs (keys at real size also two runs of the dialogs alone). Single key and frame times moved up to 3 times between runs here: the 25-row demo's keys measured 4 to 6 ms in one run and 16 to 25 ms in another on the same machine, so compare a time with the 25-row time of its own run.

| What | before: real | before: XL | with 25 rows | after: real | after: XL | Passes after (real / XL) |
|---|---|---|---|---|---|---|
| Sidebar, first frame | 216 to 382 | 2,000 to 3,300 | 30 | 30 to 39 | 52 to 54 | yes / yes |
| Redraw of the whole view, median / worst | 28 to 52 | 468 | 1 to 3 | 5 / 21 to 24 | 8 / 29 to 34 | median only |
| Sidebar scroll, median / worst | 11 / 15 | 93 / 129 | | 3 to 5 / 26 to 29 | 4 to 5 / 34 to 38 | median only |
| One incoming event | 39 to 57 | 450 to 535 | | 16 to 22 | 11 to 20 | no / no |
| Fold Channels, first / median frame | 101 to 142 / 68 | 1,350 to 1,500 / 730 to 920 | | 33 to 51 / 7 to 14 | 12 to 51 / 13 to 20 | median only / no |
| Cmd+K open / per key | 70 / 43 | 530 / 355 | 8 / 4 | 12 to 37 / 10 to 25 | 44 to 50 / 46 to 57 | as with 25 rows / key no |
| `#`, `:`, `@` key in the composer | 40 to 45 | 341 to 344 | 6 | 6 to 18 | 11 to 29 | as with 25 rows / no |
| Channel browser open (rows ready) / key | 82 (180) / 42 | 660 (1,100) / 360 | 9 (56) / 9 | 9 to 37 (40 to 96) / 7 to 12 | 35 to 48 (88 to 142) / 11 to 13 | yes / key yes, rows just over |
| Channel browser scroll, median / worst | 17 / 28 | 150 / 190 to 270 | 4 / 6 | 5 to 9 / 6 to 14 | 7 to 9 / 12 to 13 | yes / yes |
| Open a channel | 55 to 84 | 530 to 690 | 15 | 15 to 24 | 31 to 39 | yes / yes |
| Emoji picker, first open (images ready) | 166 (534) | 1,340 (3,070) | 23 (220) | 26 to 51 (172 to 205) | 66 to 77 (207 to 256) | open yes, images no / same |
| Emoji picker, second open / search key | 104 / 54 | 1,100 / 390 | 13 / 12 | 14 to 45 / 13 to 34 | 51 to 59 / 20 to 27 | as with 25 rows / key no |
| Open Unreads, ready / worst frame | 172 / 82 | 1,660 / 870 | 52 / 9 | 70 to 133 / 10 to 23 | 630 to 642 / 28 to 29 | at times no / no |
| Unreads scroll, median | 37 | 51 (worst 350) | | 1 to 5 (worst 25) | 4 to 5 (worst 37) | median only |

Hard messages, the newest of 40 in their channel. "before, alone" is with the demo's own 25 sidebar rows and no custom emoji, so its reactions draw names, not images.

| Message | Open, first frame: before alone / real / XL | after: real / XL | Scroll median, before real / XL | after | Redraw, before real / XL | after, median |
|---|---|---|---|---|---|---|
| 40,000 characters | 11 / 57 / 614 | 26 to 29 / 21 to 28 | 8 / 55 | 3 to 4 | 40 / 427 | 4 to 7 |
| 40,000 characters, one word | 13 / 62 / 653 | 27 to 35 / 38 to 39 | 8 / 52 | 3 to 4 | 38 / 401 | 3 to 7 |
| 5,000 line code block | 13 / 56 / 626 | 23 to 25 / 29 to 36 | 22 / 52 | 3 to 4 | 24 / 414 | 4 to 7 |
| 50 reactions | 8 / 46 / 702 | 12 to 15 / 22 to 32 | 0.5 / 7 (worst 128) | 0.4 to 0.5 | 29 / 446 | 5 to 8 |

Cause of what failed before: the sidebar built every row, and Rune laid out, diffed and painted all of them on every frame, over 95% of a redraw.

What still fails:

- At real size, keys, events and the first frame of a fold sit around the limit. The keys measure as with 25 rows, so the sidebar is no longer their cause. An event's frame has core's publish in it (median 2.5 ms at real size, one instrumented run of the dialogs) and a whole redraw. The worst redraw and scroll frames (21 to 38) are single frames and were not split.
- At XL, core's publish and search grow with the joined conversations (causes B to E above), so keys in Cmd+K and the composer stay over.
- Emoji images take 170 to 260 ms after the picker opens, as with 25 rows (220 ms).
- Opening Unreads at XL takes 630 ms until every group has its rows.

Not measured: painting on the GPU, a real account, and the network's part of a full sync.

## The scrolled up pill

`scroll_bench` messages against `06d403b2`, 7 alternating runs each: instructions retired, median, 12.65e9 before and 12.77e9 after (+0.9%), p50 0.56 and 0.59 ms, rebuilds per frame 0.00 both.

## To repeat

For 12-22, copy the bench files into that commit and adapt them.

```sh
cargo nextest run --release -p rusty-slack --test bench action_bench:: scroll_bench:: memory_bench::memory_bench memory_bench::scroll_growth memory_bench::long_session --run-ignored only --no-capture -j1 --no-fail-fast
cargo run --release -p rusty-slack --features snap --example first_frame -- --first-pixels
BENCH_SIZES=M,L cargo test -p slack-core --release --lib sync::launch::bench -- --ignored --nocapture --test-threads=1
cargo build --release -p rusty-slack --features snap
/usr/bin/time -l target/release/rusty-slack --demo --snap /tmp/snap.png --settle
```

For the large workspace (`RUSTY_SLACK_DEMO_SIZE=joined=n,users=n,unread=n,emoji=n` makes the demo that large, totals, and adds four channels with hard messages: `CSIZELONG`, `CSIZEWORD`, `CSIZECODE`, `CSIZEREACT`; `joined=0` adds only those):

```sh
BENCH_SIZES=real,XL cargo test -p slack-core --release --lib sync::launch::bench -- --ignored --nocapture --test-threads=1
RUSTY_SLACK_DEMO_SIZE=joined=2000,users=3000,unread=200,emoji=5000 RUSTY_SLACK_DEMO_CHANNELS=18800 cargo nextest run --release -p rusty-slack --test bench size_bench:: --run-ignored only --no-capture -j1
RUSTY_SLACK_DEMO_SIZE=joined=20000,users=50000,unread=1000,emoji=5000 RUSTY_SLACK_DEMO_CHANNELS=8000 cargo nextest run --release -p rusty-slack --test bench size_bench:: --run-ignored only --no-capture -j1
```

For names in a profile, build with `CARGO_PROFILE_RELEASE_STRIP=false` and run `sample <pid>`.

To compare two builds under load, run one bench of each test binary in turn under `/usr/bin/time -l` and read `instructions retired`: `/usr/bin/time -l <bench binary> action_bench::switching --exact --ignored --nocapture --test-threads=1`.

`scroll_growth` prints far back, then away, trimmed and rested for three rounds. `long_session` prints each cycle, then the trim, the GIF picker, a video, and the closed window (`CYCLES=3` for the table above).

Idle: with nothing animating, or the window hidden, the app draws no frames; an animated emoji or GIF in view costs 1.5 to 1.7% of a core.

Known costs left:

- Peak RSS of a demo start is 7 MB over 12-22. About 4 MB is more binary code resident (24.8 to 29.0 MB, with the Lato Black font, 0.66 MB, which is static and not copied to the heap). The rest is not split. The code and the font are in use, so both stay.
- Footprint at rest after #firehose was 82 to 100 MB over three rounds of one build while the live heap stayed at 23 MB. The older table shows 39 to 49 MB between runs.
- With "Drafts & sent" open beside a thread, a key that changes the draft's shown line builds every draft row again.
- The whole view is built for every event and grows with channels and loaded rows: 0.4 ms at 500 channels, 4 to 7 ms at 5,000. Goes with the planned move of the open conversation out of the model.
- A changed user still builds an open side list or pane whole: 0.85 ms with DMs open and 2.1 ms with People open at 3,000 users, 8.5 and 43 ms at 30,000. Search results and a channel's Files tab are built whole too (not measured). So is everything after more than 64 changed users at once.
- All cached users are read before the first view: about 4 ms at 3,000.
- A stream of events (100, 10 ms apart, #firehose open) costs 414 ms of UI time, median of 12 (2026-12-27), and 420 before accessibility part 2: no change there, about 5% more instructions. Median frame 6.8 ms, slowest 18.8 (best round 11.4). The older comparison with 12-22 (357 and 345 against 309 and 291) was not repeated.
- 100 events at once with another channel open cost 58 to 61 ms of UI time against 15: the "VIP unreads" section folds in, which is intended motion.
- Each view taken walks every sidebar row for folds: 0.2 ms at 500 channels, 3.5 ms at 5,000.
- A demo start reads the whole temp folder once (about 180 ms with 166,000 entries; tests no longer leave folders there). A signed-in start does not.
- Samples of repeat opens, painting / commit: a thread 44 / 36%, the emoji picker 62 / 26%. Our view code is 11 and 5%. The emoji picker's first frame is 100 M instructions of 469 M for the whole open, a thread's first one 142 M of 330 M. It stays: fewer frames is a visible change, and the painting is Rune's.
- A thread and the quick switcher open with 8 to 9% more instructions than before accessibility part 2, more than that step alone (2 to 4%). No UI time change repeats.

## Pictures

2026-12-27. Apple M2 Pro, 32 GB, release, headless (no painting, no GPU). The scene: a generated channel of 420 messages with 472 distinct pictures (120 avatars, 102 photos, 68 GIFs, 102 link images, 68 video posters, 12 emoji, 106 MB encoded on disk), 1200 x 800 pt at 1x, read from a disk cache.

"Before" is `67560e26`, before any picture work. "Now" is decodes at the drawn size and 16 MB of encoded bytes beside the disk cache, median (range) of 3 rounds.

MB of footprint / live heap:

| | Before | Now |
|---|---|---|
| Before opening | 23.5 (22.0-23.8) / 3.9 | 21.4 (21.3-23.9) / 4.0 |
| Opened | 42.7 (41.0-44.1) / 22.5 | 30.1 (29.7-31.8) / 12.7 |
| Scrolled through | 233 (223-239) / 162, peak 167 | 153 (149-171) / 106, peak 113 |
| Left the channel | 223 (213-234) / 154 | 154 (149-172) / 101 |
| After the trim | 223 / 137 | 149 (139-150) / 90 |
| At rest | 223 / 126 | 149 (139-150) / 79 |
| Decoded | 64.9 MB in 48 handles, 44 out of view | 64.5 MB in 238, 234 out of view |
| Encoded in memory | 63.7 MB | 15.9 MB |

Per scrolled screen, million instructions and allocations:

| | Before | Now |
|---|---|---|
| Pictures, first pass | 412 (411-414), 15.6k | 398 (398-399), 15.3k |
| Pictures, second pass | 376, 8.7k | 306 (304-307), 10.5k |
| #firehose, first pass | 379, 5.7k | 379, 5.7k |
| #firehose, second pass | 239, 4.6k | 239, 4.6k |

The second pass makes more allocations than at `498ed418` (7.4k) and 3% more instructions (297): bytes now come from disk again. `scroll_bench` on #firehose and #design did not move, and #design stays within its target. UI ms per frame is no measure here: the same build with the same instructions gave a p50 of 0.3 to 2.5 ms. The rise seen with the smaller decodes (0.4 to 1.6 ms) is that noise. The walks over all handles (`evict`, `reap_decode_errors`) each ran under 2,000 times in the 12,600 frames of the four passes.

### What the footprint is

The roughly 100 MB nobody had explained is memory `malloc` keeps after it was freed. At rest after leaving, `vmmap` showed 208 MB of dirty `MALLOC_SMALL` against 120 MB of live heap (`498ed418`), plus 12 MB of empty `MALLOC_LARGE`. It is not GPU memory (headless has none) or the bench's own data. The app uses the same allocator, so it has this too, with its textures on top (not measured).

Asking for it back does nothing here: `malloc_zone_pressure_relief(NULL, 0)` returned 0 and left the footprint as it was (macOS 26.5.2, 3 rounds at `ad696d6b`, a temporary probe in the bench). Each call took under 0.01 ms, and the next scroll pass cost the same as without it (393 M instructions per screen, #firehose 241 against 240). A 30 line C program that frees 511 of every 512 blocks of 1 KB, 16 KB or 1 MB gets nothing from it either. So the app does not call it.

| Median (range), MB | Footprint | Live heap |
|---|---|---|
| At rest after leaving, 6 runs | 160 (148-189) | 77-79 |
| Left a second time, 6 runs | 107 (88-124) | 80 |
| Then window closed, every handle and byte dropped | 107 (88-124) | 6 |
| Text only, #firehose at rest, 6 runs | 59 (46-64) | 39 |

The footprint can fall later without a lower peak (the second leave), but not by dropping handles: the close took 73 MB of live heap and no footprint. So neither dropping handles at rest nor on close is done.

The decoded budget was tried at three sizes, with 16 MB of encoded bytes:

| Budget | Footprint at rest | Second pass, M instructions |
|---|---|---|
| 64 MB (kept) | 139-150 | 306 |
| 48 MB | 131-144 | 373 |
| 32 MB | 103-117 | 401 |

### Checks that were fine

- Decodes run off the UI thread.
- No row changes height when its pictures arrive (0 of 420).
- Idle for 20 s: a GIF scrolled out of view, a hidden window and Reduce Motion draw 0 frames. A GIF in view draws 466 to 491.
- A GIF playing in view for 5 s takes 3.2 billion instructions at source size and 4.1 billion scaled to its box, so it keeps its source size.
- In an 1800 x 1200 pt window at 2x, the view is 12 MB of pixels, and scrolling 5 screens back and up again shows no placeholder.

### Flick

From the newest message to the oldest loaded one in about a second, 200 ms a fetch, no disk cache. Fetches that ended after the stop before all 8 pictures in view were in (`slow_source::pictures_flick_fetch`):

| A free slot goes to | Fetches |
|---|---|
| the oldest ask (one run) | 136 |
| the newest ask | 126 |
| the waiting picture drawn last (now; 3 runs, 502 to 515 ms) | 18 |

From the disk cache they are decoded 10 to 21 ms after the stop.

### Repeat

```sh
cargo nextest run --release -p rusty-slack --test bench picture_bench::pictures_memory picture_bench::pictures_scroll picture_bench::pictures_flick picture_bench::pictures_back scroll_bench:: --run-ignored only --no-capture -j1
cargo nextest run --release -p rusty-slack --test bench picture_bench::pictures_idle picture_bench::text_scroll picture_bench::pictures_rows slow_source::pictures_flick_fetch --run-ignored only --no-capture -j1
PICTURES_VMMAP=1 cargo nextest run --release -p rusty-slack --test bench picture_bench::pictures_memory --run-ignored only --no-capture -j1
```

The pressure relief probe is not kept. To repeat it, call the function after `rest()` in `picture_bench::pictures_memory` and report again.

## A large table

2026-12-28, Apple M2 Pro, 32 GB, release, demo data, headless, one run: a 200 x 20 table fully expanded takes 6.4 ms a scroll frame (p50; p95 6.8, max 7.8), and the last "Show 50 more rows" 65 ms (`table_bench::`).

## Conversation windows

2026-12-29, Apple M2 Pro, 32 GB, release, demo data, headless (no GPU surfaces, which a native window adds), main window 1200 x 800 on #firehose, extra windows 800 x 720 with #general, #design and #links. Footprint and live heap, median of 3 (1 MB is 1,048,576 bytes):

| Windows | Footprint | Live heap |
|---|---|---|
| 1 | 59.6 MB | 42.3 MB |
| 2 | 63.2 MB | 47.2 MB |
| 3 | 69.0 MB | 53.0 MB |
| 4 | 76.9 to 77.6 MB | 61.1 MB |
| 1, the extra ones closed again | 75.5 MB | 47.6 MB |

About 6 MB of footprint (4 to 8) and 6 MB of live heap a window. After closing, 5 MB of heap stays, and two more rounds of opening and closing add 0.4 MB. The footprint of one run started at 97 MB and fell to 67 MB after closing.

The heap that stays is what visiting those channels keeps anyway (2026-12-30, one run each, a temporary probe, main window on #random): opening and closing windows of #general, #design and #links left 5.3 MB more live heap (20.0 to 25.3 MB, 25.6 after a second round), while the main window visiting the three and coming back left 6.7 MB (26.7, then 27.1). It is in few blocks (about 500 more), so large buffers, not rows. Nothing is released.

Instructions of the whole process, median of 5 (`window_bench::costs_alone`, `costs_beside`):

| | One window | With #general beside |
|---|---|---|
| Typing 60 keys in #firehose | 1,686 M | 1,725 M |
| Event elsewhere | 46 M | 74 M |
| Message | 58 M | 65 M |
| Reaction | 83 M | 90 M |
| Edit | 58 M | 64 M |
| Thread reply (varies 48 to 104) | 82 M | 90 M |

The window beside rebuilds only for an event that changes what it shows: here the event elsewhere, which posts in #general. The other four leave it alone, and cost 6 to 8 M more than with one window (before 2026-12-30, when every publish rebuilt it: 77, 114, 77 and 103 M). It rebuilds twice for the 60 keys. When every key rebuilt it (61 commits), typing took 2,458 M.

With one window, against the branch before the windows could open (`f239fdfd`, interleaved): switching, typing, start and idle are within 1% (median of 5). Incoming events took 1.3% and scrolling 5.4% more (11 runs), both from what main brought in between: against main (`b3fde9f1`) the two are within 0.1%.

A steadier count shows no scroll cost step. On 2026-12-30, the UI thread alone (`thread_selfcounts`), 464 frames of four flicks in #firehose after one such pass, 7 interleaved runs each, a temporary probe: 8.394 M instructions a frame both at `f239fdfd` and at `6ca6963a` (runs within 0.5%), 99.9 and 100.2 allocations a frame. The first pass was 9.364 and 9.365 M. So the 5.4% above, a count of the whole process, is not in the UI thread's work, and was not split by commit. The incoming events' 1.3% was not measured again.

```sh
cargo nextest run --release -p rusty-slack --test bench window_bench:: --run-ignored only --no-capture -j1
```
