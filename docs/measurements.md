# Measurements

The figures in the README's comparison with Slack desktop.

| | Rusty Slack | Slack desktop |
|---|---|---|
| App size on disk | 51 MB app (both binaries, release bundle) | 312 MB (`Slack.app`) |
| Memory | 180 MB peak at start, 181 MB after 20 channel opens (demo data, headless) | 674 MB across 7 processes, normal use |
| Startup | 112 ms to first frame (headless demo, no cache) | Loads the web app |

Measured on one Mac. Sizes come from `du -sh` and a release build. Slack's memory is the summed RSS of its running processes (`ps -axo rss,comm`). Ours is the peak RSS (`/usr/bin/time -l`) of a headless demo snapshot run, so it covers startup and one drawn frame, not a long session. Our numbers are from a release build on an Apple M3 with 24 GB, demo data, headless, median of 3: peak RSS at start with one frame (179.7 MB with `--settle`, against 148 MB measured earlier by the same method) and after 20 channel opens (181.0 MB), and time to first frame with no cache (111.5 ms). Start from a real cache is not measured. The two memory numbers are not like for like.
