# Measurements

The figures in the README's comparison with Slack desktop.

| | Rusty Slack | Slack desktop |
|---|---|---|
| App size on disk | 51 MB app (both binaries, release bundle) | 312 MB (`Slack.app`) |
| Memory | 180 MB peak at start, 181 MB after 20 channel opens (demo data, headless) | 674 MB across 7 processes, normal use |
| Startup | 112 ms to first frame (headless demo, no cache) | Loads the web app |

Measured on one Mac. Sizes come from `du -sh` and a release build. Slack's memory is the summed RSS of its running processes (`ps -axo rss,comm`). Ours is the peak RSS (`/usr/bin/time -l`) of a headless demo snapshot run, so it covers startup and one drawn frame, not a long session. Our numbers are from a release build on an Apple M3 with 24 GB, demo data, headless, median of 3: peak RSS at start with one frame (179.7 MB with `--settle`, against 148 MB measured earlier by the same method) and after 20 channel opens (181.0 MB), and time to first frame with no cache (111.5 ms). Start from a filled cache (`crates/app/examples/first_frame.rs`, same Mac, median of 5) takes 52 ms to the first frame with the sidebar rows, of which 4 ms loads the cache. The clock starts with Rune's headless run, so process launch and app setup are not in it. The cache is invented: 200 channels, 80 DMs, 20 group DMs, 3,000 users and 100,000 messages in 26 MB, just written, so the disk cache is warm. That frame has no messages yet: the open conversation is read only after the session comes from the Keychain, and neither the Keychain nor a real account's cache is part of the measurement. The two memory numbers are not like for like.
