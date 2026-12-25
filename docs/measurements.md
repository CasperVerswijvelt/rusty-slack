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

To repeat (for 12-22, copy the bench files into that commit and adapt them):

```sh
cargo nextest run --release -p rusty-slack --test bench action_bench:: scroll_bench:: memory_bench::memory_bench --run-ignored only --no-capture -j1 --no-fail-fast
cargo run --release -p rusty-slack --features snap --example first_frame -- --first-pixels
BENCH_SIZES=M,L cargo test -p slack-core --release --lib sync::launch::bench -- --ignored --nocapture --test-threads=1
cargo build --release -p rusty-slack --features snap
/usr/bin/time -l target/release/rusty-slack --demo --snap /tmp/snap.png --settle
```

Idle: with nothing animating, or the window hidden, the app draws no frames; an animated emoji or GIF in view costs about 2% of a core.

Known costs left:

- Peak RSS of a demo start is 7 MB over 12-22. About 4 MB is more binary code resident (24.8 to 29.0 MB, with the Lato Black font, 0.66 MB, which is static and not copied to the heap). The rest is not split. The code and the font are in use, so both stay.
- Footprint differs by about 30 MB between runs of one build, while the live heap stays the same.
- With "Drafts & sent" open beside a thread, a key that changes the draft's shown line builds every draft row again.
- The whole view is built for every event and grows with channels and loaded rows: 0.4 ms at 500 channels, 4 to 7 ms at 5,000. Goes with the planned move of the open conversation out of the model.
- A changed user still builds an open side list or pane whole: 0.85 ms with DMs open and 2.1 ms with People open at 3,000 users, 8.5 and 43 ms at 30,000. Search results and a channel's Files tab are built whole too (not measured). So is everything after more than 64 changed users at once.
- All cached users are read before the first view: about 4 ms at 3,000.
- A stream of events (100, 10 ms apart, #firehose open) costs more UI time than on 12-22: 357 and 345 ms against 309 and 291, measured side by side in two runs on one day, with the same number of frames. The earlier 252 against 110 came from different runs under different load.
- 100 events at once with another channel open cost 58 to 61 ms of UI time against 15: the "VIP unreads" section folds in, which is intended motion.
- Each view taken walks every sidebar row for folds: 0.2 ms at 500 channels, 3.5 ms at 5,000.
- A demo start reads the whole temp folder once (about 180 ms with 166,000 entries; tests no longer leave folders there). A signed-in start does not.
