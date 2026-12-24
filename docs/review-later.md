# Review later

Defaults taken while Casper was away ("Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."). One line each: phase, choice taken, alternative, cost of changing it later.

## Live validation (2026-12-20)

- For Casper: `chat.scheduleMessage` and `chat.scheduledMessages.list` answer `not_allowed_token_type` for the session token, so scheduling cannot work as built. The web client likely schedules through web-only `drafts.*`; verifying that needs those methods on the slack-live allowlist. Decision pending with Casper.
- Thread load keeps the newest 1000 replies of a longer thread (Slack's first replies page is the newest, the cursor goes older) and drops every cached reply before storing them, so no older cached reply sits behind a gap · alt: keep older cached replies · cost: a lower bound on `Store::replace_thread` again.
- Replies are never paged with `oldest` and a cursor: live, Slack then skips replies · alt: none · cost: none.

## Phase 1 defaults

- Phase 1 · Gateway event shapes come from public docs; `slack-probe` was not run against the live gateway (it reads the Keychain, nobody was there for the prompt) · alt: record real shapes once with a `--gateway` probe mode · cost: a small probe task, then parser fixes if shapes differ. Partly confirmed live 2026-12-20: `hello`, `pong`, `reconnect_url` and `message`/`bot_message` parse; no other event type arrived in 3 x 150 s.
- Phase 1 · The connection counts as up only after the gateway's `hello` · alt: treat the first frame as connected · cost: one line, but only the live check shows whether `hello` arrives.
- Phase 1 · Composer is focused when a conversation opens, and your own send jumps the list to the bottom (as Slack) · alt: no auto-focus, no jump · cost: one line each.
- Phase 1 · Auto mark read: conversation open, window focused, list at the bottom, after 1 s · alt: mark only on Esc · cost: small.
- Phase 1 · Mentions between counts refreshes: every DM and group DM message counts; in channels `@you`, `@channel`, `@here`, `@everyone` count · alt: follow per-channel notification prefs · cost: needs the prefs API.
- Phase 1 · Hover toolbar has only Add reaction, Reply in thread and More (Edit, Delete) · alt: Slack's full toolbar (quick reactions, forward, save) · cost: new API work per action.
- Phase 1 · Thread pane width 400, min 320, max 720 (derived; Slack's own numbers are not public) · alt: measure a live client · cost: three constants.
- Phase 1 · Opening another conversation closes the thread pane · alt: keep it open across switches · cost: small.
- Phase 1 · Inline edit buttons say "Cancel" and "Save" (Slack's label not confirmed) · alt: "Save Changes" · cost: copy only.
- Phase 1 · "Connecting to Slack" banner after 3 s offline, in the existing banner style · alt: Slack's own wording and look (not public) · cost: small.
- Phase 1 · Group DM thread checkbox reads "Also send to the group" · alt: whatever Slack shows live · cost: copy only.
- Phase 1 · Delete always asks to confirm; saving an empty edit opens the delete confirm (as Slack) · alt: none needed · cost: none.
- Phase 1 · Own-message echo matching (review escalation): an echo matches a pending send by shown text, else the oldest pending send; a send hidden by a non-text match shows "Not sent" if its post fails, never silently disappears · alt: send a client message id and match on it · cost: needs Slack's undocumented `client_msg_id` behaviour.
- Phase 1 · Every read event from another client is applied as it is, older cursors (Mark unread) included, unless a local mark waits to be sent · alt: honour an older cursor only with an unread count above 0 · cost: small, depends on real event shapes. Not checkable with slack-live: no read event from another client was recorded.
- Phase 1 · Emoji picker: search plus a grid of standard emoji, first 288 results, no categories, no names on cells (superseded by phase 2: categories, tabs, name footer, custom section) · alt: Slack's full picker with categories and a name preview · cost: a picker task (issue filed).
- Phase 1 · Dev builds compile dependencies at opt-level 3 (fixed the 30 fps scrolling); the first build after a clean is slower · alt: build `scripts/run` in release · cost: one script line.

## Phase 2 defaults

- Phase 2 · emoji.list shape taken from public knowledge, no probe run · alt: one probe run · cost: a parser tweak if the live shape differs. Confirmed live 2026-12-20.
- Phase 2 · Media requests send only the `d` cookie, GET and https only, to an allowlist (`*.slack.com`, `*.slack-edge.com`, `*.slack-files.com`; gravatar and wp.com without cookie), redirects followed within it, max 3 · alt: also send the xoxc token as Bearer for files.slack.com · cost: one header if files return the login page live.
- Phase 2 · The cookie goes to any `*.slack.com` host, including other workspaces' subdomains · alt: only the team's own host plus files and edge hosts · cost: small.
- Phase 2 · Disk media cache in `<data dir>/media/`, file name is the sha256 of the URL, cap 300 MB, oldest access evicted first, no index (superseded in phase 4: `<data dir>/media/<team id>/`) · alt: SQLite index · cost: contained in one module.
- Phase 2 · Image preview box max 360 x 360 at 100%, never upscaled; file card 288 wide x 60 tall (design units); numbers derived, not measured · alt: measure live Slack · cost: constants.
- Phase 2 · Custom emoji are 22 px in text and 16 px in reactions; unknown or failed ones show `:name:` (in the picker a placeholder box) · alt: other sizes · cost: constants.
- Phase 2 · Download button saves to ~/Downloads with ` (1)`, ` (2)` on a clash, shows Downloaded, no Finder reveal, quarantine flag set, files held in memory up to 512 MB (issue filed for streaming) (superseded in phase 4: streamed, 1 GB cap) · alt: save dialog, reveal in Finder · cost: small.
- Phase 2 · Demo run by a human downloads generated bytes to ~/Downloads; snaps, agents and tests have no downloads folder and the button is disabled · alt: always disabled in demo · cost: one condition.
- Phase 2 · Notifications: every DM and group DM message, in channels `@you`, `@channel`, `@here`, `@everyone`; never own messages or the open focused conversation; thread replies only when mentioning you or in a DM; title is the partner or `#channel`, body `Author: text` plain, 150 chars, system sound · alt: per-channel prefs · cost: prefs API.
- Phase 2 · Muted channels still notify, as the mute flag is not parsed (issue filed) · alt: parse mute now · cost: one sync field and a rule.
- Phase 2 · Notifications use `rune-notify`, real only when `CLAUDECODE` is unset and not a snap or test; the first post raises the macOS permission prompt; unbundled builds may drop posts; a notification click opens the channel, then the thread; a redelivered message (same ts) does not notify twice · alt: a bundled build only · cost: none.
- Phase 2 · Cmd+K switcher: 560 wide, top-centre, 8 recents when empty, fuzzy subsequence with prefix, word start and run bonuses, 10 results, people are users with an existing DM, Up/Down wrap, selected row accent blue · alt: Slack's exact behaviour, also starting new DMs (needs a write call) · cost: matcher and modal tweaks.
- Phase 2 · Recents (newest 50) live in a disposable cache table; with none, sidebar order · alt: settings file · cost: small.
- Phase 2 · Drafts live in the cache DB table `drafts`, which the schema bump never drops (needs a real migration to change); saved 400 ms after the last edit and on quit (wait up to 3 s); a send keeps the draft until the post succeeds · alt: a separate drafts database · cost: move one table.
- Phase 2 · Pencil marker for channel rows with a draft only (not threads); a mention badge wins over the pencil · alt: pencil on thread drafts too · cost: small.
- Phase 2 · Settings file `<data dir>/settings.json`, atomic write, unknown fields ignored, corrupt file gives defaults, failed writes dropped silently, nothing saved in demo or snap · alt: show an error · cost: small.
- Phase 2 · Zoom steps 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200 % on Cmd = / - / 0 (Chromium steps, not Slack's measured ones) · alt: Slack's steps · cost: one array.
- Phase 2 · Themes: Slack's eight preset names plus Custom with one sidebar colour; only Aubergine is measured, the rest are derived; light/dark still follows the system (superseded 2026-12-23: Preferences can force it), dark mode keeps a dark sidebar; Custom with no colour is Aubergine; custom selected row is a lightness shift · alt: Slack's exact palettes · cost: data only (`docs/reference/slack-themes.md`).
- Phase 2 · Preferences is an in-window modal (Cmd ,) with one section, Themes (superseded: more sections since); the hex field takes six digits only and applies live; 12 custom swatches · alt: a second window, more sections · cost: small.
- Phase 2 · Emoji picker (#9): tabs per group (one representative emoji each, Custom first and only when the workspace has custom emoji), footer with the hovered `:name:` always present, tabs disabled while searching, no frequently used, each emoji once under its first shortcode, search results unchanged (max 288) · alt: usage tracking, hidden footer · cost: small.
- Phase 2 · Tab jump is an instant scroll from fixed row heights (section header as tall as a cell row) · alt: sticky headers or measured offsets · cost: offsets must match layout constants.
- Phase 2 · Scroll bench has a `#design` channel (avatars, an image every 3rd message, animated emoji); acceptance is p95 within 10% of #firehose and under 8.3 ms in release; decoded image budget 64 MB, memory LRU 64 MB of encoded bytes · alt: other budgets · cost: constants.
- Phase 2 · Failed media is retried after 60 s, and the app also keeps its own retry clock (issue filed to let core own it) (superseded in phase 4: core owns the retry, the app keeps no clock) · alt: core only · cost: a refactor of `ui/media.rs`.
- Phase 2 · Core drops the `t` file token query from file and avatar URLs before storage; group DM rows get no avatar; cache schema is bumped for avatars, files, custom emoji and recents (disposable) · alt: keep tokens · cost: none.
- Phase 2 · `tooling` is off in default release builds; the app cargo feature `snap` enables it for release snaps; release `--snap` without it fails fast; the startup guard refuses every Rune tooling flag and `RUNE_INSPECT_*` without demo, and such a run is headless · alt: tooling always on in release with a full guard · cost: one feature flag.

## Phase 3 defaults

Taken while Casper was away, grouped by area.

### Search

- Phase 3 · Search uses the documented `search.messages` only, by relevance, 20 per page, sent as a form POST with the token in the body; the Files, Channels and People tabs came later with other calls · alt: `search.modules` after a probe, or GET · cost: a new source method and tabs; GET puts the token in URLs.
- Phase 3 · Results open on Enter, not live; the dropdown shows on focus (five modifiers, plus people and channels for a plain word) and hints are picked by click only · alt: live results, keyboard selection · cost: debounce and more calls, a selection index.
- Phase 3 · Cmd+G opens search, Cmd+F prefills `in:#channel ` (group DMs nothing), Cmd+K stays the switcher; Enter drops the field's focus; Esc closes the dropdown, clears the text, then leaves the field · alt: other keys or a different Esc ladder · cost: small.
- Phase 3 · A `from:` or `in:@` name matches the handle, display or real name of users in memory (any case, lowest id on a tie) and goes as `<@U1>`; an unmatched one goes as typed · alt: every cached user · cost: a store query by name.
- Phase 3 · `during:<month>` without a year counts the current month as begun, later months are last year; `-before:`, `-after:`, `-on:`, `-during:` stay words; `has:` accepts any value and an unknown one matches nothing locally · alt: strictly past months · cost: one comparison.
- Phase 3 · Highlights map onto spans by finding each highlighted word in the parsed text; a word only inside markup (link address, mention id) highlights nothing · alt: an offset map inside the mrkdwn parser · cost: a parser change.
- Phase 3 · A result outside the sidebar is labelled from the match ("#name", the DM person, group handles from the `mpdm-` name); a later page is asked only after the last one finished; a failed search shows "Couldn't search. Try again." on the search only · alt: `conversations.info` · cost: a new source method.
- Phase 3 · Result stamps follow the message clock, 24-hour ("Dec 14th at 16:28"; rows "14:05" and "December 14, 2026") in the core zone · alt: a 12/24 preference, Slack's "Today" and "Yesterday" · cost: a setting and call sites, a clock in the row builder.
- Phase 3 · Demo search scans an index of the demo store built at the first search (about 0.25 s in debug) and demo pins are `Profile.pins` outside the pinned data · alt: none · cost: none.
- Phase 3 · A result click sends `JumpToMessage` then `CloseSearch` and the field keeps its text; result rows hover with `row_hover` · alt: clear the field, a stronger hover or a "Jump" affordance · cost: one line, one token.

### Jump

- Phase 3 · A jump loads 25 messages before and 25 after; the row gets a yellow tint at 20% that holds `HIGHLIGHT_HOLD` (2 s) from the moment its list is presented (after `Motion::ENTRANCE` for an opening pane), then fades over MEDIUM; Reduce Motion keeps the fade; mention chips on it use `mention_flash` · alt: no flash, hold from mount · cost: one token; a pane opening eats its hold.
- Phase 3 · A jump selects the conversation at once with no rows until the window answers; a failed window falls back to the cached latest page and the error status · alt: keep the old view until the answer · cost: a navigation counter.
- Phase 3 · A reply jump centres the channel window on its parent and flashes the reply in the thread (`ViewState.thread_highlight`); thread to thread fades through (`docs/motion.md`) · alt: a field on `ThreadView` · cost: none.
- Phase 3 · A conversation missing from the sidebar is named from the open search's match (else "#<id>"), never joins the sidebar and ends when another conversation opens · alt: `conversations.info` · cost: a new source method.
- Phase 3 · While a jumped window has newer messages, latest-page refetches write the cache only and live messages wait; Esc marks read up to the last loaded message; newer pages hold 100; older pages of a jumped window are not cached; opening it from the sidebar goes back to its latest; a refetch that overlaps the window joins it · alt: a refresh leaves the jump · cost: one branch in `fetch_history`.
- Phase 3 · Which end of a `history_range` over `limit` Slack answers is unprobed; the code handles both (2 or 3 calls, at most 12, bounds halving) and past 12 the conversation silently shows its latest messages · alt: probe Slack's order once and page one way, a notice "Couldn't load messages after this one" · cost: a probe run with Casper's session then deleting the halving branch; a view flag and copy. Confirmed live 2026-12-20: `oldest` alone answers the `limit` messages right after it, with both bounds the window anchors at `latest`, `has_more` says more exist; fixed in this change: one call per page, the halving search and the fallback to the latest messages are gone.
- Phase 3 · A jumped list does not stick to its end while newer messages exist and asks the next page within 400 px of the end (`LOAD_NEWER_DISTANCE`) · alt: only at the very end · cost: a visible wait.
- Phase 3 · Scrolling to the row uses Rune's `scroll_center_in_instant` once on mount (error under 1 px headless); a list that mounts again after its jump started ends the flash at once · alt: our own offset estimate and correction · cost: correction code.

### Workspaces

- Phase 3 · Rail: every workspace tile stacked at the top (pitch 38), "+" under the last, Home and the rest below; Slack's real multi-workspace rail was not measured · alt: one tile with an expandable switcher · cost: rail layout only.
- Phase 3 · The active tile never shows a dot or badge, as Slack; others show a white 8 px dot (12 with its ring) or a red `danger` count badge capped "99+", the badge wins · alt: aubergine badge, dot on the active tile · cost: one token, one condition.
- Phase 3 · Clicking the active tile opens the workspace menu (name, url, Sign out with confirm); a switch closes the menu and the confirm; rail keys do nothing under a modal; after a sign-out the workspace now at that index takes over · alt: a context menu · cost: small.
- Phase 3 · Sign out is local only: the platform store item, `sessions.json` entry and cache file go, Slack's session is not revoked (`auth.signout` not called); a failed store delete still signs out and the session returns at next launch · alt: revoke too · cost: one API call, which also ends the browser session.
- Phase 3 · A signed-out tile from an auth failure shows dimmed with "Sign in again", which runs the same helper as "+" (every team it returns is added, the first becomes active); "+" is disabled in demo, snap, under `CLAUDECODE` and while the helper runs · alt: a per-team re-sign-in · cost: helper arguments.
- Phase 3 · A failed sign-in or add shows one fixed sentence, "Couldn't sign in. Try again.", as a red banner with Dismiss over the main view; a cancel is silent · alt: a toast, detail text · cost: one flag.
- Phase 3 · The active workspace is remembered in `settings.json` (not in demo or snap) · alt: always the first · cost: none.
- Phase 3 · With more than one workspace signed in, a notification body is `<workspace>: <body>` since `rune-notify` has no subtitle; a click switches workspace first · alt: a native subtitle in `rune-notify`, a title prefix · cost: one format in `notify.rs`.
- Phase 3 · `SessionStore::load(team)` reads one team's secret; each core loads its own on its thread · alt: `load_all` per core · cost: one trait method.
- Phase 3 · The team icon is cached in the workspace table (schema 7) and is None when only `image_34` exists (initials drawn) · alt: memory only, fall back to `image_34` · cost: one column, one key.
- Phase 3 · `Status::SignedOut { by_user }`: after a user sign-out the core ignores commands; from `Core::start(Source::Session)` it changes memory only · alt: an error status · cost: one branch.
- Phase 3 · Each workspace owns its image handles over one shared decoder cache, so the decoded-size budget is per workspace · alt: one map keyed by team and media key · cost: budget split in `media.rs`.
- Phase 3 · Second demo workspace "Northwind Labs" (invented name): ticks every 9 s (main 5 s), avatars `demo:avatar-6..12`, shared custom emoji, generated team icons for both demo teams, host `<team id>.slack.com` · alt: its own emoji set · cost: a profile field.

### Presence and typing

- Phase 3 · Presence is subscribed for self and open DM peers only (cap 500, over it the most recently active, ids sorted); dots on DM rows, DM header, switcher DM rows and the rail self avatar, never on message avatars (as Slack); away is a hollow ring; colour is the measured `presence_active`; while you set yourself away by hand your own dot stays away, whatever Slack reports as your presence · alt: message avatars too, sidebar order for the cap · cost: subscription growth, one sort.
- Phase 3 · Typing expires 6 s after the last event (undocumented); lines "X is typing", "X and Y are typing", "Several people are typing"; a not yet known user shows "Someone"; a thread uses the event's `thread_ts` when present, else the channel · alt: hide until named · cost: one fallback.
- Phase 3 · Our typing frames go out at most one per 3 s per conversation (documented), only while connected and for a non-empty edit; a frame that could not be sent starts no throttle · alt: none · cost: none.
- Phase 3 · Demo presence: you active, every second other user away, each live tick flips the next one; typing shows 2 s before the live ticker's plain message in the open conversation only, and the message lands where the typing showed · alt: typing before every message · cost: planning each event ahead.
- Phase 3 · Muted conversations never notify, DMs included, not even for mentions; the row is dimmed (text only, 50%), not bold, and keeps its mention badge; muted is the union of `muted_channels` and `all_notifications_prefs` (shapes unprobed), cached in a `muted` table (schema 8) · alt: mentions still notify, memory only (a muted row shows bold until sync) · cost: one rule, a table. Partly checked live 2026-12-20: both prefs are strings in `users.prefs.get`; their contents were hidden by the redaction.
- Phase 3 · A sync keeps boot's mute lists unless a mute `pref_change` came in while it ran (one generation counter); a `pref_change` replaces only its own list, an unreadable value changes nothing · alt: per-pref generations · cost: a counter per pref.
- Phase 3 · A muted row has `unread` false and `muted` true, so "unread" in the view means drawn as unread · alt: raw `unread` plus a `bold` flag · cost: one field.
- Phase 3 · `im_created` and `mpim_joined` queue a follow-up sync even while one runs; `im_close` and `mpim_close` (undocumented, parsed alike) hide the DM until a sync lists it open, `im_open` or a new message; a close for the open conversation keeps its row until another opens · alt: `conversations.info`, hide at once · cost: more syncs on reconnect bursts, a blank header title.
- Phase 3 · The demo mutes #random (3 mentions) in the main workspace and #lab-notes in Northwind, and #firehose gets one mention of you near its end · alt: none · cost: none.

### Platforms

- Phase 3 · Windows and Linux use keyring `windows-native` and `sync-secret-service` with `crypto-rust` (no OpenSSL to install); CI builds and tests there, nothing is run interactively · alt: `crypto-openssl` · cost: one feature name.
- Phase 3 · Windows downloads get no Mark of the Web (quarantine is a macOS-only no-op elsewhere) · alt: write the `Zone.Identifier` stream · cost: one cfg'd function.
- Phase 3 · CI has no GPU skip switch (no test needed one, UI tests use the CPU painter), skips snaps with `RUSTY_SLACK_SKIP_SNAP=1`, and runs `scripts/gate full` with `cargo test --no-fail-fast`, on `workflow_dispatch` too, with `Swatinem/rust-cache` pinned to a commit and a 60 min timeout · alt: a skip helper, stop at the first failure · cost: a helper and an env line, one flag.

### Look

- Phase 3 · Self mentions, `@here`, `@channel` and `@everyone` (`Span::Broadcast`) keep the yellow tint, light fill `#fffae0`; other users' and channel mentions get the link colour at 15% alpha · alt: none · cost: tokens.
- Phase 3 · The typing line row is always reserved under the composer (channel 19.5 px, thread 18.75 px, so the thread composer's bottom space is not the measured 9.6) and fades out over SHORT · alt: a tighter line that clips nothing · cost: a few px less reply list height.
- Phase 3 · The title-bar field at rest is the measured translucent pill, placeholder white at 70%; focused it takes the pane colour with dark text (derived); `search_hit` is Slack yellow `#f2c744` at 40% (25% dark), bold; the field already draws at weight 400 · alt: reuse `highlight_yellow` (too pale) · cost: one token.
- Phase 3 · The rail self avatar shows your initial until the image loads; the DM header dot sits left of the title, 9 across, no gutter ring · alt: none · cost: none.

## Phase 4 defaults

Taken while Casper was away, one heading per task of the backlog phase.

### Drafts on quit (#19)

- Phase 4 · Unsaved drafts are mirrored on the caller side; when the core thread is busy past the 1 s quit wait (Keychain read, a blocking first sync), quit writes them through its own SQLite connection · alt: a longer quit wait only · cost: a slow start can still lose a draft at quit.
- Phase 4 · `launch_team` knows its cache path before its thread starts; every other core (`start_with`, and `launch`, which only tests use) learns it from `Store::path` in `Ctx::new`, so a quit before that (during `launch`'s Keychain read) has no path and writes nothing directly; the plan had `None` there · alt: only `launch_team` and `start(Session)` · cost: one line in `Ctx::new`.
- Phase 4 · A core still waiting for a readable session writes each draft edit into its cache at once, without the 400 ms debounce · alt: write them only at flush · cost: a few lines in `wait_without_session`.

### User names (#2)

- Phase 4 · Names refresh live through the gateway `user_change` event (shape from public docs, unprobed) and by refetching each cached user once per app run, in the background, when first needed · alt: a 24 h TTL with a fetched-at column · cost: a schema bump and a stale check. Not checkable with slack-live: no `user_change` arrived in 450 s of gateway.
- Phase 4 · A `user_change` is applied only to users already in memory or the cache, so the cache does not fill with the whole workspace · alt: store every changed user · cost: drop one check in `realtime::on_user_change`.
- Phase 4 · A background refetch that fails keeps the cached user and is not retried that run · alt: requeue on failure · cost: a few lines in `user_refresh::run`.
- Phase 4 · The background refetch yields to foreground user fetches: one `users.info` at a time, and none more that run after a rate limit · alt: share `USER_FETCHES` with the foreground and retry after `Retry-After` · cost: a retry timer and a shared limiter in `user_refresh`.

### Media on sign-out (#22)

- Phase 4 · Media is cached per workspace in `<data dir>/media/<team id>/`, 300 MB each, deleted on sign-out; the old shared flat files are deleted once at launch · alt: one shared folder with a per-file team index · cost: an index to keep in step.
- Phase 4 · The old flat media files are deleted on the calling thread in `launch_all` before any core starts (a one-time cost after upgrade); a team id with no letters or digits gets no disk media · alt: delete on a background thread · cost: a thread spawn and a test that waits for it.

### Downloads (#15, #16)

- Phase 4 · The streaming call returns a new `MediaError::Html` and `MediaError::Io(ErrorKind)` and takes an `allow_html` flag (not the mimetype); the core part file is removed on every failure; tokio `fs` and `io-util` features added to slack-api · alt: pass the file mimetype, a separate error type · cost: a signature change in `Client` and `SlackSource`.
- Phase 4 · Downloads stream to the part file, capped at 1 GB (Slack's upload limit); without hard links the final name is created exclusively and the part copied into it; a quarantine flag the volume cannot store is skipped · alt: no cap; `renamex_np` on macOS only · cost: one constant; a cfg'd call.

### Emoji picker and sign-in text (#18, #6)

- Phase 4 · #18 closed as not reproducible: a tab jump never clamps (the last section, Flags, is taller than the grid) and the footer already clears when a hovered row scrolls away; no code changed · alt: keep a guard for a future short last section · cost: a pinned-tab state in the picker.

### Keyboard message actions (#10)

- Phase 4 · Up in an empty composer edits your last message again (Slack's default, Casper's ask on the edit box; it had focused messages for #10), and Shift+Up focuses the newest message; in a focused message E edit, Delete or Backspace delete, R react, T thread, Up and Down move, Esc or Down past the newest back to the composer; it shows its hover look and toolbar · alt: Up focuses messages and Cmd+Up edits (the #10 choice, reversed) · cost: swap two key branches and their tests.
- Phase 4 · Message keys are plain unmodified keys (E, R, T match either case; Shift or Cmd chords do nothing); the focus is dropped, not kept, when the message list is covered by an edit, menu, picker, modal or search results, and when the composer takes the focus; T on a thread reply opens its thread root; the thread pane has the same keys but T, which does nothing there (a reply has no thread of its own); the focus is also dropped on a conversation or thread change, and a live delete of the focused message gives the focus to its composer · alt: accept Shift chords; keep focus across a modal and restore it on close · cost: a few lines in `message_key` and `focused_ts`.

### Split sync.rs (#20)

### Split ui/mod.rs (#20)

### Test helpers (#21)

### Media retry (#17)

- Phase 4 · The `Core::media` call answers `None` for a failure older than the retry interval, so the UI's normal ask goes through · alt: a separate "retry due" query or a `MediaState::RetryDue` · cost: `None` now also means "failed long ago".
- Phase 4 · The app keeps a clockless set of keys that failed and have not loaded since, for the `:name:` fallback during a retry · alt: a core state for "failed, retry running" · cost: a second copy of the failed flag in the app.

### Snap check in CI (#3)

- Phase 4 · Snap on macOS and Linux, skipped on Windows (per-OS `skip_snap`) · alt: skip on all three, or loosen the geometry check for Windows fonts · cost: Windows has no snap coverage; #3 stays open for the Windows font miss. (Phase 6: Windows runs it, see below)

## Phase 5 defaults

- Phase 5 · Hover toolbar built only for the hovered or focused row (alternative: build hidden on every row, as before; cost: about 40% slower scroll frames). Changing later: one function in message_actions.rs.
- Read state: Slack's read position is the only truth, local marks show optimistically and one shared drain sends each channel's latest wish, single marks first, batch marks 1.2 s apart; a queued Mark all read mark sends the position at the press, so later messages stay unread; a newer cursor from Slack (another device read further) raises it, nothing lowers it, and server values never cancel it (alternative: track own echoes and confirmed cursors, as in waves C to E; cost of the alternative: four review rounds of races). Changing later: read_state.rs and read_marks.rs.
- Read wishes live in memory only; quitting before a queued mark is sent leaves Slack at its old cursor (alternative: persist wishes in the store; cost: a table and replay on start).
- Undo of Mark all read sends its marks 1.2 s apart like the batch (alternative: send at once; cost: likely rate limits on large undos with 3 tries).

### Plan defaults (D1 to D21)

D21 is under "DMs and Activity views (T10)" below.

- Phase 5 · D1 Sections use the web-only `users.channelSections.*`; a list call that fails or parses to nothing falls back to the built-in Channels and Direct messages sections, and writes then fail with an error toast · alt: local-only sections · cost: lenient parsers, and a wrong shape shows the fallback. List shape confirmed live 2026-12-20 (type `temporary_channels` is new); the writes were not run.
- Phase 5 · D2 Collapse state is client-local, per workspace, in the store's cache table `collapsed` (no API found) · alt: a guessed `is_collapsed` on `set` · cost: collapse does not sync between devices, and a cache schema bump resets it.
- Phase 5 · D3 Sort is one sidebar-wide `channel_sort` pref written with `users.prefs.set`: Alphabetical (`default`) and Recent activity (`recent`); `priority` and `recent_dms` read as Recent activity; DMs always sort by recent activity · alt: per-section sort in the `channel_sections` pref · cost: one parser.
- Phase 5 · D4 Sections are not reordered (no API found); order is the API's linked list, unknown sections after · alt: guess `next_channel_section_id` on `set` · cost: a menu entry later.
- Phase 5 · D5 Starred is the `stars` section; star and unstar move the channel with `channels.bulkUpdate`, an unstarred channel back to Channels (a DM to Direct messages) · alt: a separate star flag · cost: none.
- Phase 5 · D6 A collapsed section still shows its unread rows and the selected row (Slack's behaviour) · alt: hide all rows · cost: none.
- Phase 5 · D7 Later uses web-only `saved.*`; Remind me sets `date_due` only (In 20 minutes, In 1 hour, In 3 hours, Tomorrow 9:00, Next week) and fires nothing · alt: documented `todos.*` (token scope unconfirmed) · cost: one source swap.
- Phase 5 · D8 Activity uses web-only `activity.feed` plus `messages.list` for bodies; filters All, Mentions, Threads, Reactions; R toggles read, C clears (marks read and hides until the next run, no clear API found) · alt: C = read only · cost: a hidden-key set. `activity.feed` confirmed live 2026-12-20; `messages.list` inconclusive (empty reply, ids may not have substituted).
- Phase 5 · D9 Threads uses web-only `subscriptions.thread.getView`, unread first then newest, root and up to 2 latest replies per item; opening marks it with `subscriptions.thread.mark` · alt: inline reply in the view · cost: a composer per item. Contradicted live 2026-12-20: threads carry no `unread_replies` key, so every unread count read 0; fixed in this change (latest replies newer than the root's `last_read`). `subscriptions.thread.mark` confirmed.
- Phase 5 · D10 Unreads lists conversations with unread messages, mentions first then sidebar order, up to 20 messages per group and 25 groups; Esc marks a group read; Mark all read has Undo for 10 s · alt: Slack's sort options · cost: a menu. Confirmed live 2026-12-20: `oldest` = the read cursor answers the oldest 20 unread, as intended; more than 20 unread is not signalled (`has_more` is dropped).
- Phase 5 · D11 Mark all read is optimistic, then `conversations.mark` per conversation, sequential, 1.2 s apart, honouring `Retry-After`; a failed one shows a toast and drops its wish, and the next server value corrects the display · alt: parallel calls · cost: one constant.
- Phase 5 · D12 Mark unread sends `conversations.mark` with the message's ts minus 1 µs, so it and everything after are unread; the divider moves at once. Option-click and U work in the channel pane only: thread replies are not on the channel read cursor · alt: a thread-level mark · cost: a second cursor path.
- Phase 5 · D13 Cmd+N finds people already known locally (cache, DM peers, message authors); no `users.list` (decision 2026-12-18) · alt: edge `users/search` · cost: people you never met are not findable.
- Phase 5 · D14 The browser lists public channels with `conversations.list` (200 per page, at most 10 pages), filters locally, joined ones marked; join only · alt: edge `channels/search` · cost: very large workspaces see the first 2000.
- Phase 5 · D15 History back and forward: per workspace, 50 entries, records conversations and views, not thread panes · alt: unbounded · cost: none.
- Phase 5 · D16 Option+Up/Down walk the visible sidebar rows (top items included, collapsed rows skipped); Option+Shift+Up/Down only unread rows, no wrapping; Cmd+J scrolls to the "New" divider message instantly, with no highlight hold (the divider marks the place), and does nothing without one · alt: wrap around, or highlight like a jump · cost: a flag.
- Phase 5 · D17 Files uses documented `files.list`: the 50 newest files visible to you; a click downloads · alt: Files stays disabled · cost: one view.
- Phase 5 · D18 Create channel: name normalised to lowercase with spaces as `-`, a Private toggle, the new channel opens; no invite step · alt: Slack's multi-step flow · cost: more screens.
- Phase 5 · D19 Row menus: Star or Unstar, Move to section (list and New section), Mark as read when unread, Leave channel (channels only); header menu: Rename, Delete (custom only), Collapse all; Close DM is out · alt: Slack's full menus · cost: more items.
- Phase 5 · D20 Section collapse animates its rows' height over MEDIUM (a size change); views swap instantly like conversations · alt: no animation · cost: none.

### Extra logged costs

- Phase 5 · A section's `channel_ids_page` is not paged, so channels past its first page show under Channels · alt: follow the cursor · cost: extra calls per section. Not checkable with slack-live: every sampled section had an empty `channel_ids_page` (it has `count`, so a full page can be detected).
- Phase 5 · Opening Unreads costs up to 25 history calls, DM previews up to 30 calls per run, the browser up to 10 calls (a rate limit leaves a partial list) · alt: lazy or cached loads · cost: complexity and stale data.
- Phase 5 · View messages (Unreads, Threads, Activity, Later) stay in memory, never in the cache: no offline views · alt: cache them · cost: a schema and invalidation.

### Activity (T6a)

- Phase 5 · The Activity badge counts unread items of the newest All page (30), loaded once after the first sync; `client.counts` has no activity count · alt: page until no unread is left · cost: a badge capped near 30 and stale until the view loads again (Phase 6: refreshed on live events, see below). Confirmed live 2026-12-20: `client.counts` has no activity count.
- Phase 5 · A failed `messages.list` shows the items without bodies instead of an error · alt: fail the view · cost: items with only actor and channel.
- Phase 5 · A failed clear shows the item again, unread · alt: keep it hidden · cost: none.
- Phase 5 · A live `thread_marked` with `last_read` before the newest reply sets the thread to at least 1 unread reply (the event carries no count) · alt: reload the Threads view · cost: the count may be low until the next load.

### Later and Files (T6b)

- Phase 5 · Later lists open items only; a completed item leaves the list and its row stops showing Saved · alt: a Completed tab · cost: one filter and a tab. Superseded 2026-12-24: Later has In progress, Archived and Completed tabs.
- Phase 5 · The saved set loads after the first sync and again on each Later open (10 pages of 50 at most); a list answer that crosses a local write is dropped and read again (#77), at once while no list has loaded yet, else within about a minute; a star list answer that crosses a local write or a live section event is dropped and read again within about a minute · alt: merge it · cost: a change made elsewhere can show up to a minute late.
- Phase 5 · Live `saved_*` and `star_*` events (shape unconfirmed) only trigger a reread of the list, at most one a minute (#77) · alt: apply the event's fields · cost: a wrong shape clears reminders set elsewhere.
- Phase 5 · Remind me on an unsaved message saves it with the time; Save on a completed item reopens it (`saved.update` uncompleted) · alt: refuse both · cost: none.
- Phase 5 · Due labels use 24-hour time without a leading zero ("Due tomorrow at 9:00"), "Due in N hours" only for later today, and refresh when the view publishes (keyed by minute) · alt: a 12-hour pref · cost: a format switch; the app needs a minute tick for a live countdown.
- Phase 5 · Remind me labels: "In 20 minutes", "In 1 hour", "In 3 hours", "Tomorrow at 9:00", "Next week (Monday at 9:00)" · alt: Slack's right-aligned times · cost: copy only.
- Phase 5 · Complete shows "Marked as complete" with Undo (`Command::UncompleteSaved`, added for it) · alt: no undo · cost: one command.
- Phase 5 · Files lists page 1 of `files.list` (50), loaded again on each open, with the first channel, then private channel, then DM it was shared in · alt: paging · cost: one load-more command.

### Channels and new message (T7)

- Phase 5 · The browser shows a partial list (`partial`) both when a page fails mid-way and when the 10-page cap leaves more; a first page that fails is an error, retried at the next open · alt: a Retry for the missing pages · cost: one command.
- Phase 5 · The browser row shows the topic, else the purpose · alt: purpose first, as Slack's browser · cost: one line.
- Phase 5 · Join closes the browser and opens the channel; Join on a channel already in the sidebar only opens it · alt: keep the browser open · cost: none.
- Phase 5 · Leave applies to channels only (DMs and group DMs are closed, not left); a refused leave puts the row back but not the selection · alt: reopen it too · cost: a few lines.
- Phase 5 · Channel names keep Unicode lowercase letters and digits; everything else becomes `-` · alt: ASCII only · cost: one predicate.
- Phase 5 · `Command::CloseCreateChannel` (added) clears the modal's error when it closes · alt: the app ignores stale state · cost: one command.
- Phase 5 · People search leaves you out, needs a non-blank query (blank lists nobody), ranks a name starting with the query, then a word starting with it, then any match, at most 20 · alt: list you last, or recent DM peers on a blank query · cost: a ranking rule.
- Phase 5 · Users store `is_bot` and `deleted` (schema 10) so the picker can skip them; the bump resets the cache once (collapse state included) · alt: skip only users loaded this run · cost: one reset.
- Phase 5 · OpenDm opens a shown DM or group DM with the same people without calling Slack; more than 8 people shows a toast · alt: always `conversations.open` · cost: none.
- Phase 5 · A new group DM runs a sync first (the reply has only the id); one still missing after it is added from the picked people · alt: add it at once · cost: one sync per new group DM.

### Channel browser, leave, create (T12a)

- Phase 5 · The browser modal is derived, not measured (640 wide, 56 tall rows, plain points like the quick switcher; the height is `min(window - 96, 720)`, see T12b); a row shows `# name`, a "Joined" check, "N members · topic", and a Join or Leave button on hover and on the keyboard selection; a row press joins (a joined channel opens) · alt: View without joining (out in D14) · cost: none.
- Phase 5 · Leaving from the browser keeps it open (the row flips to Join); leaving from the sidebar menu or the header name menu has no confirm, also for a private channel (it needs an invite to return) · alt: a confirm modal for private channels · cost: one modal.
- Phase 5 · `#general` is told apart by its name (`ChannelRow::can_leave`), not Slack's `is_general` flag, which the API types do not carry; its Leave channel shows disabled · alt: parse `is_general` through the store · cost: a schema bump. Contradicted live 2026-12-20: userBoot, `conversations.list` and `conversations.info` channels carry `is_general`; fixed in this change: userBoot's flag decides (held in memory, no schema bump), the name only when no channel carries it.
- Phase 5 · The channel name in the header opens a one-item menu (Leave channel) for channels only; DMs keep a plain title · alt: Slack's channel details dialog · cost: a large dialog.
- Phase 5 · The create form shows the name as Slack takes it while typing (`live_channel_name`, core): "Plan " gives "plan-", so a name can be typed word by word; the final trailing hyphen is trimmed by core · alt: normalise on submit only · cost: none.
- Phase 5 · The create form follows core's `create_channel` state; it closes when that state clears after a publish that showed it, or when the open conversation changed (the created channel opens; views are coalesced, so the busy state may never be seen) · alt: a created-channel event from core · cost: one command or field.
- Phase 5 · The Create channel button of the browser closes the browser first (core `CloseBrowser`), then opens the form; Esc in the form sends `CloseCreateChannel` · alt: stack the form over the browser · cost: nested modal focus.
- Phase 5 · "Add channels" is the last row of the Channels section, hidden while the section is collapsed, with Slack's "+" at x 85 and text at x 101.5 · alt: always visible · cost: none.

### Unreads and Threads views, Home (T9)

- Phase 5 · A mark all read empties the Unreads view at once (core drops groups whose conversation is no longer unread) and Undo brings them back with the messages already loaded · alt: leave the groups until the view opens again · cost: a read-state filter in `unread_rows`.
- Phase 5 · View message rows draw text only: no reactions, files, day lines, toolbar or edit, because those act on the open conversation · alt: read-only reactions and file cards · cost: two more render paths.
- Phase 5 · Unreads focus starts on the first group; Esc marks it and the focus moves to the next, so Esc repeats down the list; Left and Right fold and open (app-local, reset when the view opens) · alt: no initial focus · cost: one first key press.
- Phase 5 · A whole Threads card is the press target (opens the conversation and thread pane); an Unreads message click jumps to it · alt: a Reply button per card · cost: one control.
- Phase 5 · View loading uses message-shaped placeholder rows (as the channel list) and per-group placeholders in Unreads · alt: sidebar-style bars · cost: none.
- Phase 5 · Ctrl+1 changes nothing while a conversation shows (Home is already there); views do not keep their scroll position across swaps · alt: restore scroll per view · cost: a per-view offset.
- Phase 5 · While a view is shown the conversation's sidebar row does not look selected · alt: keep both selected · cost: none.

### DMs and Activity views (T10)

- Phase 5 · `DmRow.time_label` (core): the time today, "Yesterday", the weekday within a week, else "Nov 29" (with the year when it is another one); the DMs view refreshes it with the minute · alt: Activity's "Dec 14th at 16:28" stamp · cost: one formatter.
- Phase 5 · (Superseded in T10b by the side list rows below.) An Activity item draws a headline (small actor avatar, bold name, verb, time) over the message row, so a mention shows the author twice; `ActivityItem::headline` (core) builds the words · alt: headline only, or message row only · cost: one extra line per item.
- Phase 5 · A reaction's emoji is the standard one; a custom emoji draws as `:name:` · alt: resolve it through the custom emoji map in the view · cost: one lookup and an image path.
- Phase 5 · Activity focus starts on the first item; Up and Down move it and scroll it into view, R toggles read, C clears and the focus stays at the same index, Enter or a click opens it (a click also focuses it); none act while the thread pane's composer has the focus; the focus resets when a view or filter opens · alt: no initial focus · cost: one first key press.
- Phase 5 · The selected filter tab is not pressable (current place); a filter change reopens the view and resets scroll and focus · alt: keep per-filter scroll · cost: a per-filter offset.
- Phase 5 · The rail's Activity badge is the red count of `activity_unread`, shown also while the view is open, with the workspace badge's measured size · alt: hide it while open · cost: none.
- Phase 5 · D21: rail DMs, Activity and Later show their list in the sidebar column (same card and width, own header), the picked item opens beside it; Home brings the channel sidebar back; Unreads, Threads and Files stay pane views · alt: all lists in the message pane (as built first in T10) · cost: a sidebar slot that swaps content, a second view slot in core.
- Phase 5 · A pane view (Unreads, Threads) opened over a side list keeps the list; a side list or a conversation closes the pane view; while only a side list shows, the conversation beside it is open (auto-mark, notifications, Esc, ViewedLatest) · alt: a side list hides the conversation as a pane view does · cost: one rule in `shown_conversation`.
- Phase 5 · History entries keep the side list shown with them: Back to a conversation brings back the list (or the channel sidebar) it was opened beside · alt: record views only · cost: one field per entry.
- Phase 5 · Option+Up/Down beside a side list walk its conversations in list order, each once (Activity and Later items map to their conversation; opening goes through OpenChannel, no jump to the item) · alt: walk the items and open them as a click does · cost: a NavTarget for items.
- Phase 5 · The rail selects Home, DMs or Activity only while no pane view covers the conversation; with a pane view none is selected so each item can be pressed to return · alt: keep the side list's item selected under a pane view · cost: none.
- Phase 5 · Side list rows (derived, not measured): DMs two lines (name and time, preview), Activity three (who and time, the rest of the headline, the message as one plain line), 32 avatar, sidebar colours, the open DM's row on the selection fill; Activity filter tabs compact (11 pt, 4.5 padding) to fit the 218 card · alt: Activity's full message rows · cost: no reactions or formatting in the list.
- Phase 5 · Opening a side list takes the focus from the composer so its keys (Activity: Up, Down, R, C, Enter) work; they act only while the composer is empty and not focused · alt: a list focus ring · cost: a click into the composer to type.

### Later, Files, More and save (T11)

- Phase 5 · The rail gets a Later item (bookmark) between Activity and Files; Files and More are pressable. More opens a menu (Unread messages, Threads, Browse channels) beside its item; the item shows selected while the menu is open, Ctrl+0 opens the same menu · alt: no Later item (sidebar row only) · cost: one rail slot.
- Phase 5 · Core ticks at every full minute and publishes while a side list shows, so due and time labels move on (`minute_ticks`; the app has no timer) · alt: an app timer sending a command · cost: one task per core.
- Phase 5 · `SavedItem.preview` (core): the message's words on one line (the author is `message.author`), mentions with their sign, emoji as characters; empty while the body is unknown · alt: the app flattens spans · cost: logic in app.
- Phase 5 · A Later item shows the conversation name, the due label (red and bold when overdue), the author's avatar and name and up to two lines of the preview; on hover Complete, Remind me (the options, plus Remove reminder when a time is set) and Remove from Later appear, and stay while the Remind me menu is open · alt: a More menu per item · cost: one menu.
- Phase 5 · The toolbar gets a Save button (bookmark, filled red when saved, "Remove from Later"); More now shows on every message, with Remind me about this (submenu) and Save for later above Edit and Delete (yours only) · alt: More stays yours only, Save and A and M the only ways for others' messages · cost: Remind me reachable only by M.
- Phase 5 · A saves or removes the focused message; M opens the reminder options under its toolbar, a pick sends `SetDue` (which saves it); the message menu has no Remove reminder (a row does not know its time) · alt: add `due` to rows · cost: a field.
- Phase 5 · "Saved for later" (bookmark, 10 pt, tertiary) sits above a saved message, level with its text, also in view rows · alt: a tint on the row · cost: none.
- Phase 5 · A Files row is a type tile, the name, "sharer · place · date" and "TYPE · size"; a click downloads, the right edge then says Downloading, Downloaded or "Failed, click to retry"; rows are disabled while there is no downloads folder · alt: a Download button per row · cost: one control.
- Phase 5 · More holds Unread messages, Threads and Browse channels (all rail tabs are shown, so nothing hidden) · alt: Slack's hidden-tab list (Canvases, Lists, Huddles...) · cost: none until those views exist
- Phase 5 · Later shows open items only, no In progress / Archived / Completed tabs · alt: Slack's tabs · cost: a tab row and a saved.list filter. Superseded 2026-12-24: Later has In progress, Archived and Completed tabs.
- Phase 5 · Files rows show a type icon, no image thumbnails · alt: thumbnails through the media cache · cost: a media fetch per row
- Phase 5 · Files opens in the message pane next to the Home sidebar · alt: its own sidebar column (All files, Canvases...) as Slack · cost: a side list like Later

### New message and browser fixes (T12b)

- Phase 5 · Create channel uses a Make private checkbox · alt: Slack's switch or its multi-step Public/Private radio flow · cost: a switch component
- Phase 5 · The New message pane is not a modal: Cmd+K and the browser open over it. It closes on Esc, on Send, when the open conversation changes and when a command shows something else (OpenChannel, a view, a search, a jump, Back or Forward); the draft text and chips are dropped, also when the open then fails (a toast) · alt: keep a draft per pane · cost: a stored draft and a rule for when it clears. Superseded: a closed pane whose Send waits is kept and comes back if the open fails; Send empties the field and the pane stays until the conversation opens; waiting files go with the pane like its text.
- Phase 5 · Send is core's `OpenDmAndSend { users, text }` (open, then send); the pane closes at once, so the old conversation shows until the DM opens · alt: keep the pane until `selected` changes · cost: a pending state and a rule for an already open DM. Superseded: Send is `OpenDmAndSendDoc { users, doc }` and the pane stays, showing "Sending", until core has the conversation. A conversation with files waiting gets the new files and text in its composer, unsent; past 10 files, or while it is sending, all stays in the pane. Such a refused pane is kept when the user leaves it, until Esc.
- Phase 5 · Send is disabled without a chip. Enter in the To field picks the highlighted person, or with an empty query and chips opens the conversation (and sends the text, if any); a query with no match does nothing · alt: Enter opens at once · cost: none.
- Phase 5 · At 8 people the dropdown stops listing and Enter adds no more (Slack's group DM limit) · alt: a message under the field · cost: a line of copy.
- Phase 5 · The emoji button of the New message composer is disabled (the picker inserts into a conversation's composer); the formatting strip is drawn disabled as everywhere · alt: route the picker to the pane's text · cost: a picker target.
- Phase 5 · The To field hint says what D13 allows: only people you have talked to before are found · alt: Slack's own copy, not recorded here · cost: none.
- Phase 5 · A hovered browser row takes the selection with an instant fill swap (no fade between rows); the Join or Leave button fades in over SHORT · alt: a fading fill under every row · cost: a layer per row.
- Phase 5 · The browser is `min(window height - 96, 720)` tall whatever the number of rows, its list filling the rest · alt: height by content · cost: a measured list.

### Read-state keys (T13)

- Phase 5 · Option-click acts on the whole message row; a link, reaction or button inside takes its own press. In the thread pane Option-click, U and the More menu entry do nothing or are absent (thread replies are not on the channel read cursor) · alt: mark the thread read state · cost: a thread mark path.
- Phase 5 · The More menu's "Mark unread" sits under Save for later, for every channel message · alt: first in the menu, as Slack · cost: none.
- Phase 5 · Shift+Esc, Option(+Shift)+Up/Down, Cmd+[, Cmd+] and Cmd+J go through the window's key preview, so they work from the composer; they do nothing under a menu or modal, and Shift+Esc not while a composer holds text or a message is edited · alt: only outside fields · cost: none.
- Phase 5 · Option+Up/Down start from the view shown, else the open conversation; from a place not in the list, Down opens the first row and Up the last · alt: do nothing · cost: none.
- Phase 5 · Cmd+J centres the divider message with an instant scroll unless it is already visible; none while a pane view shows · alt: align it to the top · cost: a scroll mode.

## Phase 6 defaults

Casper: "Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."

- Phase 6 · #36 A full sync whose store write fails still applies Slack's newer cursors that raise a queued Mark all read, to the wish and the row together under one lock; nothing else from that fetch applies · alt: apply no read state (the queued mark could then send its older press-time position) · cost: one function.
- Phase 6 · #30 A failed sync runs again only when a Refresh (or another sync ask) came during it, once per ask, with its refetch of the open conversation; a failure alone never retries, a sign-out never · alt: retry with backoff · cost: a timer.
- Phase 6 · #36 A sync works out its raises and the read state it keeps again under the lock that applies its convs: a wish or mark made during the fetch is neither raised nor overwritten · alt: decide before the store write · cost: none.
- Phase 6 · #35 A fetch (counts or full sync) that started before a channel's read state last changed here (a mark, mark unread, Mark all read, Undo, a mark Slack took or refused) leaves that channel's read state alone; the next server value corrects it. A newer cursor that raises a queued Mark all read still applies; realtime `*_marked` events always apply. The record of changes is cleared past 1024 channels, so a fetch in flight then may show an older read state · alt: forward-only apply of stale values · cost: breaks Mark unread.
- Phase 6 · #28 A move or star removes the channel from every section that lists it, also when it moves into the section it already shows in · alt: only the shown one (old) · cost: none.
- Phase 6 · #28 The move still inserts into the target section when that section already lists the channel (one code path; Slack's handling of a repeat insert is unprobed) · alt: send only the removes · cost: one condition.
- Phase 6 · #32 The Activity badge reloads page 1 of the All feed after a live mention the sidebar counted (not in a DM, not a reply only in its thread), a reaction by someone else to your own message when that message is loaded, and `thread_marked`; one reload at a time, at most one per 10 s (`ACTIVITY_REFRESH`), a trigger meanwhile asks for one more after it; a failure stays quiet · alt: local count math per event · cost: extra `activity.feed` calls (web-only), up to 6 a minute.
- Phase 6 · #32 Each badge reload starts 2 s after its trigger (`ACTIVITY_SETTLE`), so Slack's feed has the new item · alt: reload at once · cost: one constant.
- Phase 6 · #32 A badge reload puts page 1 on top of the loaded All feed, replacing items by key; older items, loaded pages and the cursor stay, and items that left page 1 keep their state · alt: replace the list as opening the view does · cost: the open view can keep an item Slack dropped until it loads again.
- Phase 6 · #24 Windows snap check allows 1.58 px on "message row, with header" (runner fonts measure 54.50 against 53.12), 1.0 elsewhere · alt: skip the snap on Windows · cost: one table entry
- Phase 6 · #34 The image tests' `wait` draws a frame each poll and ends only when every key asked for has a decoded handle (`all_requested_images_decoded`, test-support) after the last frames too; the cause was core forgetting an ask and only a draw asking again, with `wait` not drawing · alt: a production re-ask on wake · cost: none, a test-support predicate.
- Phase 6 · #38 The saved set's `loaded` flag is set when a list load ends in success or failure (quiet loads too), but not for a stale answer that asks again; the snap settle waits for it only in a workspace whose status is Ready (other states never load) · alt: wait for it in every workspace (a failed sync would stall a snap) · cost: one condition.
- Phase 6 · #38 check-snap keeps reading each row's own background (gutter column) in its avatar and continuation scans: the snap waits for the saved set, so tinted saved rows are always present · alt: scan against the pane colour (breaks on tinted rows, failed Linux and Windows CI) · cost: none.
- Phase 6 · #33 Later rows are cached per (channel, ts) and Activity rows per item key, each with the message record they were built from; a hit moves the stored record and row to the next publish and is reused while the message equals the record and the `RowKey` is unchanged, a rebuild copies the message once; an unlisted entry leaves the cache at the next publish · alt: a body revision bumped at every write site (the plan's wording) · cost: one message copy per rebuilt entry, a compare per publish, no write site to miss.
- Phase 6 · #26 Section collapse stays local: public research found no collapse field, param, pref or event, and the web client keeps it client-local; #26 stays open for a probe · alt: guess is_collapsed on users.channelSections.set · cost: a probe, then one field.
- Phase 6 · #35 A refused mark touches the channel, so a fetch already in flight leaves it locally read until the next server value (reconnect or Refresh) · alt: a refusal does not touch · cost: one line in read_marks.rs

Follow-up issues: #39

## Phase 7 defaults

Casper: "Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."

- Phase 7 · D1 Upload uses the documented `files.getUploadURLExternal`, POST, `files.completeUploadExternal` (one complete call per message, text as `initial_comment`) · alt: the web client's `files.getUploadURL`, `files.completeUpload`, `files.share` · cost: a second flow in slack-api and core; needed for rich_text with files or broadcast. Broadcast with files uses files.share since 2026-12-20 (#54).
- Phase 7 · D2 The upload POST sends raw bytes (`application/octet-stream`, explicit Content-Length) to the returned `upload_url` on `files.slack.com` only, no token, no cookie; progress counts bytes the connection took · alt: multipart, or the cookie · cost: one function.
- Phase 7 · D3 A reply with files cannot also go to the channel: the "Also send to" box is ignored for a send with files (documented complete has no broadcast) · alt: the web flow (D1) · cost: see D1. Superseded 2026-12-20 by files.share (#54).
- Phase 7 · D4 Upload limits: up to 10 files per message, 1 GB each (Slack's limit), read from disk in chunks; a pasted image becomes `Pasted image <date>.png` · alt: other names · cost: constants.
- Phase 7 · T1 The upload POST runs on its own cookie-less HTTP client without total or read timeout (reqwest's read timeout is one timer per request, so 30 s would cap every upload); instead it fails with `Error::Stalled` after 60 s without the connection taking a chunk or, once sent, without an answer · alt: a total timeout scaled by size · cost: one constant.
- Phase 7 · T1 An upload answered with any status but 200 fails as a new `Error::Status(code)`; the status line reads "The upload did not go through." · alt: reuse `Error::Http` (needs a reqwest error) · cost: none.
- Phase 7 · T2 `Message.pinned_to` is a plain `Vec<String>` (empty when absent), as the task text says; `attachments` and `blocks` are `Option` · alt: `Option` for pins too, so a partial `message_replied` update could not wipe them · cost: one type change if core needs it.
- Phase 7 · T2 Bookmarks come back sorted by `rank` and keep folder children (`parent_id` is on `Bookmark`); core decides what the bar shows · alt: drop children in slack-api · cost: a filter.
- Phase 7 · T2 `users.prefs.get` sends `prefs=<csv>` and reads the `prefs` object (shape unprobed); `chat.shareMessage` also sends `_x_reason=sendShareMessage` and `chat.deleteAttachment` sends `attachment` and `_x_reason=delete-single-attachment` as the captures do · alt: omit the reason · cost: none. Confirmed live 2026-12-20 (a `prefs` object of strings and bools).
- Phase 7 · T2 `User` status fields keep what Slack sent (`Some("")` is a cleared status, `None` absent) so partial `user_status_changed` payloads can merge; the two new user events accept a user without a handle · alt: filter empty strings · cost: none.
- Phase 7 · T3a Image boxes use the app's design units (`PREVIEW_MAX` 288 = 360 px at 100% zoom, as file previews do), and an image with no reported size gets a 288 x 160 box (360 x 200 px) · alt: raw px in core · cost: constants.
- Phase 7 · T3a "Show more" has no state in core: a row carries `text_long` (over 700 characters or 5 lines) and the app clips and expands it · alt: an expand command · cost: a command and model state.
- Phase 7 · T3a Drawn Block Kit blocks with text replace the message's own `text` (it is only their notification text, as in Slack); blocks without text (controls, dividers) and undrawable blocks leave the text, then the attachments' `fallback`, in place · alt: always show the text too · cost: one condition.
- Phase 7 · T3a `can_hide` is false on a forward (`is_share`) even though it has a `from_url`: a forward is not a link preview · alt: any attachment with `from_url` · cost: one condition.
- Phase 7 · T3a A forward card reads `message_blocks` section and header text, else the plain `text`; T2 drops `rich_text`, which is what real forwards carry, so live forwards show the plain text · alt: keep `rich_text` and draw it · cost: a rich_text type and renderer.
- Phase 7 · T3a Rows stay fresh without a `RowKey` generation for content: every change goes through `Messages::update` and `splice`, which drop the row, and Later and Activity rows compare the whole record · alt: a content generation in `RowKey` · cost: a counter bumped at every write.
- Phase 7 · T3a Image URLs on Slack hosts lose the `t` file token before they are cached; other hosts' URLs stay whole (their `t` parameter is theirs) · alt: strip everywhere · cost: none.
- Phase 7 · T3a #links is a new demo channel in Channels (the sidebar shows four rows there now); the first #firehose view and its geometry checks do not change · alt: hide it from the sidebar · cost: a Cmd+K only channel.
- Phase 7 · T3b `HideUnfurl` is refused (nothing happens, no toast) for a message that is not loaded or not yours, and for an attachment without `from_url`; the from-url check runs in the call's task and compares the loaded copy: unchanged since the removal, or still holding that link under that id · alt: the command carries the pressed url · cost: a field.
- Phase 7 · T3b The optimistic removal renumbers the later attachments' ids down by one, as Slack does, so a second hide right after addresses the right one; a failed call restores the old list only if the message still equals the one this removal made · alt: no renumbering · cost: one helper.
- Phase 7 · T3b `message_changed` is no edit when its text is the known text (or empty) and only attachments or blocks differ: `edited` is left as it was, even when Slack flags it; a present attachments or blocks list replaces the known one, an absent one keeps it, except that new text without blocks clears the blocks (as `chat.update` documents; attachments it keeps) · alt: trust Slack's flag · cost: one comparison.
- Phase 7 · T3b The demo's `chat_delete_attachment` removes the attachment from the stored message (and renumbers), so a hidden #links preview stays hidden · alt: not stored · cost: none.
- Phase 7 · T4 "Show more" expansion is UI state (`WsUi::shown_more`, keyed by message ts and attachment id), kept while the app runs, with a "Show less" link once open · alt: a core command · cost: none; the state is lost on restart.
- Phase 7 · T4 A card without a colour takes the new `card_bar` token, the sourced `base-ter` (#eaeaea light, #212428 dark); in dark it is close to the pane fill, as Slack's own · alt: a lighter dark bar · cost: one token value. Superseded by the Fix wave `card_bar` line below (#dddddd light, #4a4d52 dark).
- Phase 7 · T4 Block Kit rows are capped at the card's 600 px width; the section's image accessory is 80 px and its fields use two equal columns; context text takes the 13 px secondary look on top of the span renderer · alt: no cap · cost: one constant.
- Phase 7 · T4 The hide X shows on the card's hover through a nested hover group (opacity, SHORT in, instant out like the toolbar) and is built whenever `can_hide`; it has no keyboard focus path other than Tab · alt: build on hover only · cost: a hover state.
- Phase 7 · T4 A snap opens another demo channel with `RUSTY_SLACK_DEMO_OPEN=<channel id>` (honoured only in demo, read in `main.rs`); `--size WxH` makes the view tall enough for #links · alt: a scene test · cost: three lines.
- Phase 7 · T5 View data is `pending_files: Arc<HashMap<key, PendingStrip { files, sending, can_send_files }>>` (a struct per key, not a bare row list, to carry "Sending" and the core's send bool) and the text-restore signal `composer_restore: Option<ComposerRestore { key, text, seq }>` · alt: rows only, the app derives the rest · cost: none.
- Phase 7 · T5 `AttachBytes` takes `name: Option<String>`; without one core names it "Pasted image 2026-12-20 at 14.03.22.png" (local time, dots for the clock, extension from the type, png for an unknown one) · alt: the app names it, or Slack's "image.png" · cost: one function.
- Phase 7 · T5 Refused attaches toast "You can attach up to 10 files to a message", "Over 1 GB: <name>", "Empty file: <name>" (Slack takes no 0-byte upload) or "Couldn't open <name>" (missing, a folder, unreadable); one bad file refuses the whole drop · alt: add the good ones · cost: a filter.
- Phase 7 · T5 A failed upload toasts "Couldn't upload <name>" at once and again when a waiting or pressed Send stops on it; the tile keeps the plain status text (`user_message`); a failed complete toasts "Couldn't send the files" · alt: toast only on Send · cost: none.
- Phase 7 · T5 A Send while another send of the same composer runs hands its text straight back (one send at a time); removing every file while a send waits sends the text alone, without "Also send to"; Remove is ignored while the complete call runs · alt: queue sends · cost: a queue.
- Phase 7 · T5 The posted message shows from the complete answer (no extra fetch); unfinished files (size 0, no type, or none parsed) are fetched again after 7.5, 15 and 30 s, and at once on `file_shared` or `file_change` for a loaded message holding that file; a reply is found in its thread's first page (200) only · alt: `files.info` per file · cost: one call per file.
- Phase 7 · T5 Upload progress publishes on the first report and then at most every 100 ms; a skipped value shows with the next report or the end · alt: a trailing timer · cost: a timer per file.
- Phase 7 · T5 Demo uploads read every byte, then report progress in 15 steps over 1.5 s while live (at once otherwise); demo files carry no URL, so a posted demo image shows as a file card · alt: keep the bytes and serve them as demo media · cost: memory and a media route.
- Phase 7 · T6 Strip sizes (72 tile, 8 gap, 20 remove button, 3 bar, 12 padding) are in design units without `z`: they are derived at 100%, not measured at 80% · alt: `z`-scaled (90 px tiles) · cost: constants in `ui/pending_files.rs`.
- Phase 7 · T6 The file dialog's answer goes to the composer that had the focus when Cmd+O or the menu item was pressed, not the one focused when the dialog closes; Cmd+O does nothing in the New message pane or under a modal · alt: resolve at answer time · cost: one line. Superseded: Cmd+O attaches in the New message pane.
- Phase 7 · T6 A paste with files attaches them and ignores any image beside them (Finder puts a file icon there); an image alone attaches as `image/png` with core's pasted name; text pastes as before · alt: attach both · cost: one branch.
- Phase 7 · T6 A failed tile is outlined `danger` with a centred Retry pill and its label dimmed (the reason is the pill's tooltip); the remove X is hidden while the send runs and the tiles dim with a "Sending" label · alt: a reason line under the tile · cost: a row.
- Phase 7 · T6 The drop overlay is a blue tint with a border and an "Upload to #channel" / "Upload to thread" pill, always built and faded over SHORT; it is `inert` so the drop reaches the pane; a drop on the channel pane while the New message pane is open is ignored · alt: attach to the New message composer later · cost: files in that pane. Superseded: a drop on the New message pane attaches to it.
- Phase 7 · T6 Shots of the strip come from the scene snaps `upload-strip` and `upload-strip-failed` (the headless demo core uploads at once, so the mid-upload and failed rows are set with `edit_view`), not a demo env var: `RUSTY_SLACK_SCENES=<dir> RUSTY_SLACK_ONLY=upload-strip cargo test -p rusty-slack --test scenes -- --ignored` · alt: a demo hook in `main.rs` · cost: none.
- Phase 7 · T6 fix A non-image file is a 240 x 72 horizontal card with a 40 px icon coloured by core's `FileClass` (PDF red, Document and Code blue, Spreadsheet and Image green, Archive amber, other grey); `FileClass` gained Document and Spreadsheet, so the Files view shows them coloured too · alt: a separate pending-file enum · cost: two variants.
- Phase 7 · T6 fix A failed tile keeps its name: danger outline, a red "!" mark on the icon or thumbnail corner, and Retry in the card's second line ("Failed" + Retry) or at a thumbnail's bottom edge · alt: Retry over the tile · cost: none.
- Phase 7 · T6 fix Tiles are `pane_bg` with a 1 px `composer_border` (otl-sec) edge, the remove X is #1d1c1d with a white glyph in both themes, the progress bar sits inside the tile at its bottom edge, and the strip is drawn between the text and the bottom row · alt: strip above the text · cost: none.
- Phase 7 · T7a (D9) "This week" ends the coming Friday 23:59:59 local; on Saturday and Sunday it ends that Sunday 23:59:59; on a Friday it is that night · alt: Slack's unconfirmed rule · cost: one match.
- Phase 7 · T7a A status's day rules use your own zone: your IANA `tz`, else your `tz_offset` (exact, any minutes), else the app's zone; your self status label "Until 15:30" / "Until Friday" / "Until Dec 24" uses the nearest whole-hour zone for an offset-only user · alt: only the app's zone · cost: one enum.
- Phase 7 · T7a `SetStatus.emoji` takes a name with or without colons and is sent as `:name:`; text without an emoji is sent with `:speech_balloon:` (as the web client does), text is trimmed and cut to 100 characters, empty text and emoji send a clear · alt: the app formats it · cost: one function.
- Phase 7 · T7a A failed set or clear puts the old record back only if no live event changed you since, and toasts "Could not set the status." / "Could not clear the status."; with no known record for you, nothing shows until Slack's echo · alt: always revert · cost: one comparison.
- Phase 7 · T7a Status expiry runs on a clock that follows tokio's (wall time at the first call plus tokio's elapsed), so paused-time tests move it; one timer sleeps to the soonest end of any known user's status and bumps `RowKey.status` and `Users.expired` · alt: `SystemTime` and a poll · cost: none.
- Phase 7 · T7a A partial `user_status_changed` / `user_profile_changed` merges only the fields it sends into a known user (a payload with a handle is whole: names are replaced as before); a status sent without an expiration never ends; unknown users are still not added · alt: refetch with `users.info` · cost: a call per event.
- Phase 7 · T7a The status emoji of a user without a custom or standard match draws as `:name:` text via `EmojiRef` (unknown), like any emoji; text without an emoji shows no emoji on rows · alt: a speech balloon · cost: one condition.
- Phase 7 · T7a The demo's `users_profile_set_status` keeps the status in its user store, so a refetch of you shows it; the demo digest in `main_demo_unchanged` changed only because `UserRecord` has new `None` fields · alt: none · cost: none.
- Phase 7 · T7b The Message button is the existing `OpenDm { users: [id] }` (no new command); it also closes the profile popover, and the app sends `CloseProfile` for every other close · alt: a `MessageUser` command · cost: none.
- Phase 7 · T7b `OpenProfile` fetches `users.info` only for a user the cache lacks, or whose record has no title, zone or 192 px picture, and only once per run (`user_refresh`'s fresh set, so a user queued for the background refetch waits for that); a failed fetch leaves the id as the name · alt: a 10-minute age clock · cost: stale titles until a restart.
- Phase 7 · T7b `ProfileView` is built at every publish; core publishes each minute while a profile is open (the Later minute timer) so the local time moves on · alt: an app-side clock · cost: none. The label uses the 24 hour clock of message rows ("10:42 local time") and is empty while the user's zone is unknown.
- Phase 7 · T7b `ProfileView.status` always has an emoji (a text without one shows the speech balloon, as Slack sets it); its "Until ..." label uses that user's zone, empty without an end · alt: the viewer's zone · cost: a parameter.
- Phase 7 · T7b Demo profiles sit on existing people who write nowhere in #firehose: UDEMO6 Barbara (Staff Engineer, New York, "In a meeting", ends 5 minutes after launch), UDEMO7 Dennis (Auckland, "Vacationing", no end), UDEMO8 Edsger (Amsterdam, "Working remotely", 6 hours); Frances and Hedy have title and zone only. They write the newest message of #announcements, #help-desk and #releases, and Barbara and Dennis have DMs as the last two DM rows (4 and 3 days old), so no existing row or the first #firehose view changes. The two DM peers get a start presence (Active, Away) · alt: statuses on #firehose authors with a re-measured check-snap · cost: a measured check.
- Phase 7 · T8 `MessageRow` gains `author_id: Option<String>` (core, one field; the row had no user id to open a profile with) · alt: a command by author name · cost: none.
- Phase 7 · T8 The profile popover's picture is the popover's inner width (276 at 100%, 12 px padding all round), square, radius 8, with a 96 px initial until it loads; it opens below the name or avatar and Rune's placement flips it where there is no room · alt: edge to edge at 300 · cost: one padding.
- Phase 7 · T8 The popover lists the status (with its until label), local time, then Active or Away; no email or phone (D12) · alt: more rows · cost: rows.
- Phase 7 · T8 The status modal opens with your current text, emoji and end; Save is disabled until there is an emoji or text, and while a chosen end is in the past; the text is cut at 100 characters as typed, no counter · alt: a counter · cost: a view-data field.
- Phase 7 · T8 Presets show only while the field is empty; the preset emoji are standard ones (no custom lookup) · alt: custom aware · cost: pass the custom map.
- Phase 7 · T8 The modal, its menu and the emoji picker layer in that order (modal first, so the clear-after menu and the picker sit above it); `begin_modal` closes the workspace menu and picker first · alt: per-layer z order · cost: none.
- Phase 7 · T8 The workspace menu shows "Set a status", or with a status its emoji, text and until label (opens the modal) above "Clear status" · alt: one row · cost: none.
- Phase 7 · T8 Sizes are plain pixels at 100% in `profile.rs` and `status_modal.rs` (not `z`), as T6; the modal reuses the delete confirm's padding, radius and buttons with a 520 width. · alt: `z` units · cost: sizes would scale with the 0.8 window zoom, off the measured Slack values.
- Phase 7 · T8 Scenes for the shots: `profile`, `status-modal` and `names-status` in `crates/app/tests/scenes/profile.rs` (`RUSTY_SLACK_SCENES=<dir> RUSTY_SLACK_ONLY=<scene> cargo test -p rusty-slack --test scenes -- --ignored`). · alt: no scenes, shoot by hand · cost: none; three scenes to keep current.
- Phase 7 · T8 fix The profile card is placed under the opener's reported rect (`on_layout`, only on the open profile's opener) with Rune's vertical clamp (Left side, no flip, no fit), so it shifts up over the opener where there is no room and is never shrunk; horizontally it starts at the opener's left edge with no right clamp · alt: Rune's BottomStart (flips and shrinks, cutting the padding) · cost: one State field.
- Phase 7 · T8 fix A disabled primary button is grey: new token `primary_disabled_bg` (light #dddddd near `base-ter`, dark #35373b derived) with `text_secondary` text, in the shared `modal::button_opt` · alt: faded green · cost: one token.
- Phase 7 · T8 fix The set-status modal shows a "For <workspace name>" heading (13 bold, secondary) above the presets; the profile status is emoji and bold text, with the until label on its own secondary line. · alt: no heading · cost: one text row.
- Phase 7 · T8 fix Not doing: the huddle and more buttons beside Message in the profile popover (out of scope). · alt: draw them disabled · cost: two controls that do nothing.
- Phase 7 · T9 Pins and bookmarks load once per channel per run with the channel's open and fail quietly (the next open asks again); `pins.list` and `bookmarks.list` also run for DMs · alt: channels only · cost: one condition.
- Phase 7 · T9 `ViewState.pins` is `Some` for the open channel once `LoadPins` asked for it and stays so; the app owns whether the popover shows · alt: a `ClosePins` command · cost: a command.
- Phase 7 · T9 `pin_count` is `None` until a pin list loaded; a pin event on a channel with no loaded list updates the row and the pinner but not the count · alt: count events alone · cost: wrong counts.
- Phase 7 · T9 A pin event without a message ts (a file pin) is ignored; the list keeps only message pins; a pin made here whose message is not loaded cannot be toggled (the command does nothing) · alt: fetch the message first · cost: one call.
- Phase 7 · T9 "Pinned by" comes through `NameLookup::pinner`; the Later and Activity rows do not know pinners and show "Pinned" for a message pinned in its channel · alt: pass pins there too · cost: one argument per site.
- Phase 7 · T9 `AddBookmark` answers every call in `ViewState.bookmark_add { seq, error }`: a new `seq` with no error means the form closes, with an error it shows it; a refusal from Slack later is a toast only · alt: wait for Slack before closing · cost: a busy state.
- Phase 7 · T9 The link check message is "Enter a link that starts with http:// or https://"; a link without a scheme is refused, not guessed · alt: add https:// · cost: one branch.
- Phase 7 · T9 Folder children are hidden without any log line (core has no logging) and folders show as chips without a link · alt: a folder menu (out of scope) · cost: a menu per chip.
- Phase 7 · T9 Demo: the first `Profile::pins` channel (#general) gets the has:pin pin (by the first other user) and one by you, 5 messages further back, and the 3 bookmarks (emoji, icon, a file without link); the other `Profile::pins` channel keeps its one pin; `has:pin` search still finds only the profile's pins · alt: search from live state · cost: a search index change.
- Phase 7 · T10 Pinned tint is light #fef9ed, dark #302d21 (a muted yellow like the saved band; Slack's own value is not measured) and replaces the saved band on a row that is both · alt: reuse `saved_row` · cost: one token.
- Phase 7 · T10 The "Pinned by" line is a red pin (the Saved line's red) and the words in secondary text, 10 px like "Saved for later"; it shows wherever a row has `pinned_by` (channel, thread, views) · alt: channel list only · cost: one condition.
- Phase 7 · T10 The pin button (pin and count) shows while the count is above 0, or while the popover is open; so "No pinned messages yet" shows only after the last pin goes while the list is open · alt: always show the button · cost: a button in every header.
- Phase 7 · T10 The popover's open state is app state (core never hides the list): a press on the button, Esc, an outside press, a jump or a channel change closes it; every open loads the list again. Rows have a fixed 72 px height (12 pad, 28 header, one text line) so the card height is exact up to 480 · alt: measured heights · cost: rows with long names clip.
- Phase 7 · T10 A failed list shows "Could not load the pinned messages" with no retry button; closing and opening again retries · alt: a Try again button · cost: one control.
- Phase 7 · T10 The bar and popover sizes are the slack-ui.md values at 100% as written (44, 28, 400, 480, no 0.8 zoom scale), like the profile popover; the bar has no overflow "More" menu, a long row of chips is clipped · alt: a More menu · cost: a menu and measuring.
- Phase 7 · T10 The bar has a hairline under it and a chip without an icon or link shows no mark; a link without an icon gets a link glyph · alt: none · cost: none.
- Phase 7 · T10 The add form is the generic form modal with an optional second field (`Spec.second`, read by submit through `State::form_second`); Name is labelled "Name" with the placeholder "Optional" · alt: a dedicated two-field form · cost: duplicated chrome.
- Phase 7 · T10 `MessageRow::plain_text` (core, wraps the existing `plain_line`) gives the popover's one-line text · alt: draw spans with ellipsis · cost: a truncating span renderer. Superseded: removed in review round 1 (no caller).
- Phase 7 · T10 `bookmark_chip_opens_link` asserts through Rune's headless `Runtime::take_url_requests` (the link recorded instead of opened); no test hook of ours. · alt: a test hook that records the open · cost: a hook in production code.
- Phase 7 · T11 Forward targets are `ForwardTarget {id, label, kind, avatar, tile}` from `Command::ForwardQuery {text}` (state stays until the next query; no close command), through `jump_results` over the sidebar rows, so they match Cmd+K exactly (empty text lists recents) · alt: a close command, people without a DM · cost: one command.
- Phase 7 · T11 The fallback post (D16) also covers `Error::Unsupported` and any `not_allowed*` code; it sends `note\nlink` (the link alone without a note), as a plain top-level post · alt: only `unknown_method` · cost: one match arm.
- Phase 7 · T11 `permalink()` is the only copy-link code; no `CopyLink` command. The app passes `ViewState::workspace_url` (host, no scheme), the row's channel and ts, and the thread root for a reply. · alt: a `CopyLink` command · cost: a command and a clipboard path in core.
- Phase 7 · T11 `Toast` gets `label` ("Undo" unless set through `Ctx::toast_action`); the field holding the command stays named `undo`. The forward toast's action is `OpenChannel(destination)` · alt: rename `undo` to `action` · cost: app edits.
- Phase 7 · T11 Quick reactions: `frecency` entries count by `count` (else `visits` length), ids not starting with `E` or not a plain name (a unicode id) are skipped, ties keep Slack's order; a frecency list with entries wins whole over `emoji_use`; the model keeps names, the view resolves them (custom emoji win). Read once per sync, as its own task beside the emoji list; the app draws the defaults until then. · alt: read on every menu open · cost: a call per open.
- Phase 7 · T11 Demo `users.prefs.get` answers `emoji_use` of `white_check_mark`, `eyes`, `raised_hands`; a demo forward adds a card message (T3a shape) of the source's text to the destination. · alt: an empty demo pref · cost: the demo shows the defaults only.
- Phase 7 · T10 fix: the pins button stays in the header (D13); Slack puts it at the bar's start or as a Pins tab · alt: move it into the bar · cost: a bar that exists without bookmarks.
- Phase 7 · T10 fix: the bar's 1 px divider is a pinned child inside the 44 px bar (a sibling under the size-animated slot did not draw); the popover rows draw the row's spans with `max_lines(1)` (first paragraph only), so `plain_text` is unused there · alt: keep plain text · cost: none. (`plain_text` is now removed.)
- Phase 7 · T10 fix: a chip without a link gets the file glyph and stays disabled; an image icon not yet decoded shows the link glyph. · alt: a blank chip until decoded · cost: none.
- Phase 7 · T12 Copy link toasts through a new core `Command::ShowToast { text }` (no toast existed for the app's own notices) · alt: an app-side toast with its own timer · cost: one command.
- Phase 7 · T12 The forward dropdown lists the first five of core's matches, shows while no destination is picked (not tied to the field's focus: a press on a row would hide it first), and Enter picks the highlighted row; Enter in the note forwards; a picked destination is a chip with an X, the field returns on remove · alt: more rows, a scroll list · cost: a constant.
- Phase 7 · T12 The forward preview is a bar, author and text with "Posted in <channel title>" (no time, no View message link): it reuses the forward card's author line and text, not its footer · alt: a posted-message footer · cost: a date label from core.
- Phase 7 · T12 A quick reaction you already gave shows the own-reaction fill; More lists Forward message and Copy link after Save for later · alt: no fill, Slack's order (Mark unread first) · cost: none.
- Phase 7 · T13 Menu rows read in the app's 24-hour clock ("Later today at 13:00", "Tomorrow at 9:00"), not Slack's AM and PM · alt: AM and PM · cost: one format string.
- Phase 7 · T13 D22's weekday rules say "Tue to Fri" for Later today and "Tue to Thu" for Tomorrow, which leaves Mondays with only Next Monday; core takes Mon to Fri and Mon to Thu (Mondays get Later today and Tomorrow before Next Monday) · alt: the literal rules · cost: two conditions in `schedule_options`.
- Phase 7 · T13 Custom date text: `2026-12-24`, `24/12/2026` and `24.12.2026` (day first, 2-digit year too), `24/12`, `Dec 24`, `24 Dec 2026`, `today`, `tomorrow`, a weekday name (the next one, a week on for today's own); a date without a year that has passed means next year · alt: month first for slashes · cost: one match arm.
- Phase 7 · T13 `validate_custom(post_at, now_secs, Purpose)` takes unix seconds for both; `parse_custom(date_text, (h, m), now: DateTime<Tz>)` refuses a time inside a clock-change gap and takes the earlier of a repeated one · alt: shift the gap time · cost: none.
- Phase 7 · T13 Dialog defaults: `custom_default` is tomorrow 9:00, `remind_custom_default` an hour ahead up to the next quarter hour; the date text is ISO (`2026-12-23`) · alt: Slack's long date · cost: one format.
- Phase 7 · T13 The list order is soonest first (the task), not D23's "newest due first"; labels are "Today at 13:00", "Tomorrow at 9:00", "Monday at 9:00" (within a week), else "Dec 24th at 9:00" with no year, up to 120 days · alt: add the year past 6 months · cost: a branch.
- Phase 7 · T13 `ViewState.composer_cleared { key, text, seq }` also carries the text typed, so the app clears the composer only while it still holds it · alt: key and seq only · cost: a field.
- Phase 7 · T13 `Schedule` also deletes the composer's saved draft on success (unless edited since, as a send does) and reloads the list quietly after every write; a failed launch load leaves the count at 0 and shows nothing · alt: count locally only · cost: a call per write.
- Phase 7 · T13 `SendScheduledNow` posts through `post_message` directly (no local row, so a failure can be handed back through `composer_restore`), then refetches the open conversation; the scheduled text is shown back as typed (`edit_text`) · alt: the normal send with its failed row · cost: no instant row.
- Phase 7 · T13 The list does not give a reply's thread. Superseded by r2 below (the mapping is stored).
- Phase 7 · T13 No sidebar `TopItem` for Scheduled yet (T14b adds the row from `scheduled_count`, only above 0); with the demo's two seeded messages that row and the composer note will change the first #general view, so T14b re-measures check-snap · alt: a hidden demo count · cost: a measure.
- Phase 7 · T13 `SetDue` is unchanged: a Custom reminder time reaches it as `due`, and the app checks `validate_custom(.., Purpose::Remind)` before sending · alt: core refuses an out-of-range due · cost: one check.
- Phase 7 · T14a The chevron is enabled with text and no pending files, in the channel and thread composers (not in New message); the menu rows split core's label at " at " (`ScheduleOption::parts`) into day left and time right, in the 24-hour clock · alt: Slack's AM/PM · cost: the T13 labels Superseded by c20 (one label, no `parts`).
- Phase 7 · T14a The dialog's "now" comes from new core wrappers (`schedule_options_now`, `custom_default_now`, `check_custom_now`) over the app's zone, so the app does no time math; the check runs on every frame, so the error and the primary button follow the clock · alt: check on edit only · cost: none
- Phase 7 · T14a The time menu lists the 96 quarter hours in a 264 px scroll and does not scroll to the current value on open (motion rule: no unasked scrolling); a time that is not a quarter hour cannot be typed, the field is a menu only · alt: auto-scroll, a typed time · cost: a question for Casper, or a time parser
- Phase 7 · T14a Cancel keeps the composer text; the menu and modal use no new motion tokens (modal appears at once, fades out over SHORT like the others); Remind me's modal shows "Time zone" too and its primary reads "Save" · alt: new motion tokens for the modal · cost: tokens and a motion-rules entry.
- Phase 7 · T14b The sidebar "Scheduled" row is drawn by the app after Later while `scheduled_count > 0`, with the count as plain text (the red badge stays for mentions); core's `top_items` is unchanged · alt: a `TopItem` from core · cost: keyboard navigation (`nav.rs`) skips the row.
- Phase 7 · T14b Reschedule reuses the T14a modal with title "Reschedule message" and button "Reschedule", the same 5 minute to 120 day limits and the default of a new schedule; a pane view covers the conversation, so closing the modal focuses no composer · alt: default to the row's own time (core does not send it) · cost: none.
- Phase 7 · T14b Delete asks "Delete scheduled message?" ("It will not be sent. This cannot be undone.") through the shared confirm; Send now and Reschedule act at once · alt: confirm Send now too · cost: a dialog.
- Phase 7 · T14b The Scheduled hover actions are Send now (send glyph), Reschedule (clock) and Delete (new trash glyph), 28 wide as Later's; there is no Edit, as core has no command for it · alt: Edit · cost: a command.
- Phase 7 · T14b The composer note is "1 scheduled message" or "N scheduled messages" plus "See all" in the link colour, 24 tall above the composer box in channels only (not the thread pane or New message); its slot eases over `Motion::MEDIUM` · alt: thread pane too · cost: one call.
- Phase 7 · c18 The send chevron half is 16 wide beside the 22.4 send half in one green block (divider white at 35%, 60% of the height); the halves round their own corners, so a hover overlay rounds the inner corners too · alt: per-corner radius · cost: none.
- Phase 7 · c19 The date select shows `date_label` of the typed text; "Other date..." swaps in the text input for the rest of the modal (no way back) and Enter saves only from the input · alt: a calendar popover · cost: a popover.
- Phase 7 · c19 The date menu lists today and the next 13 days (14 rows) plus "Other date..."; the chevron stands in for a calendar icon · alt: a new icon · cost: one icon.
- Phase 7 · c20 Schedule menu rows are one left-aligned label ("Monday at 9:00"); `ScheduleOption::parts` is removed. · alt: keep the day left and time right split · cost: a `parts` method and a two-column row.
- Phase 7 · c21 The header close X reuses the thread pane's close button size; the primary button of a new schedule reads "Schedule Message". · alt: a smaller X · cost: none.
- Phase 7 · c18/T14b The sidebar Scheduled row is now core's `top_items` entry (shown with a count above 0, count in the new `TopItem.plain`), so Option+Up/Down walks onto it; this supersedes the T14b line saying core's `top_items` is unchanged. · alt: keep the row app-drawn · cost: keyboard navigation skips it.
- Phase 7 · Fix wave `card_bar` is #dddddd light, #4a4d52 dark (was the sourced #eaeaea / #212428, near invisible in dark); it also serves link preview cards · alt: the sourced tokens · cost: two token values, no longer the exact Slack token.
- Phase 7 · Fix wave The forward modal's preview stays a separate block below the note (the claim that Slack nests it inside the note box is unverified) · alt: nest it · cost: none.
- Phase 7 · Fix wave Pinned rows draw their 1 px rule as an overlay at the row's top edge (a sibling rule between rows never drew); core adds `MessageRow::date_label` ("Nov 14, 2023") for the forward preview's footer · alt: format in the app · cost: one string per row.
- Phase 7 · Minor fixes Footer dates are "Nov 30th" (core `day_label`, year only when not the current one); `MessageRow::date_label` uses it too · alt: keep "Nov 14, 2023" · cost: depends on the clock, tests pass the year.
- Phase 7 · Minor fixes Demo uploads keep their bytes in memory under `demo:upload-<file id>`; only a PNG posts as an image preview (size read from its header), other types post as a file card · alt: decode more formats · cost: bytes held until the demo exits.
- Phase 7 · Minor fixes The failed "!" mark is dropped on file cards only; a failed picture keeps it (its outline and Retry are all it has) · alt: drop it there too · cost: none.
- Phase 7 · Minor fixes The profile popover opens to the right of the opener (RightStart, 8 px gap, flips left when there is no room), top aligned and shifted by the vertical clamp · alt: below the opener · cost: it may cover text beside the name.
- Phase 7 · Minor fixes Forward target lock icon is 0.8 of the tile like the # glyph; the weights stay as they are · alt: bolder # · cost: none.
- Phase 7 · T14b A scheduled row shows you as the author (your name bold, your avatar) with "in #channel" or "to person" after it, as Slack does for a message you wrote · alt: the destination's avatar or a channel tile · cost: core row carries author, avatar and destination.
- Phase 7 · r2 A scheduled reply's thread is stored locally (store table `scheduled_threads`, written when scheduled or rescheduled, dropped on send, delete or when the list no longer holds the id), as `chat.scheduledMessages.list` omits `thread_ts` · alt: hide Send now and Reschedule for rows whose thread is unknown · cost: a store table and a schema bump; a message scheduled by another client as a reply still goes top level.
- Phase 7 · r1 One wall-clock `now_secs` (`saved::now_secs`) serves status, profile and schedule math; tests move it with `status::advance_test_clock` (a thread-local offset, hidden from docs) beside tokio's paused time · alt: an injected clock on `Ctx` · cost: a clock parameter through every call site.
- Phase 7 · r7 Author-supplied image URLs (attachment image, thumb and icons, block and bookmark images) load direct only from `files.slack.com` (with the cookie) or the image proxy; every other host, Slack's own included, goes through the proxy, and non-http(s) URLs give no image (`demo:` keys stay). An `http://` URL on a Slack host (`slack.com`, `slack-edge.com`, `slack-files.com` and their subdomains) is upgraded to `https://` first; other `http://` hosts go through the proxy as given · alt: keep Slack hosts direct · cost: Slack-hosted unfurl images are fetched by the proxy, which cannot read a private file.
- Phase 7 · r4 A restore lands after what the composer holds, split by a blank line, never over it (`merge_restore`); a toast is not added · alt: restore only into an empty composer and drop the rest, or a toast asking · cost: the person may delete the pasted text.
- Phase 7 · r5 Editing a timed status keeps its end as the first, preselected clear-after ("Today at 15:15", 24 h like every core clock) · alt: default to Don't clear · cost: one more select row.
- Phase 7 · r8 The pins title hairline (0.5 px, in flow) and the bookmarks bar rule (bottom edge) stay as they are: only the 1 px top-edge overlay is shared (`top_rule`) · alt: one helper with edge and height arguments · cost: three more parameters.

## Phase 8 defaults

Casper: "Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."

- For Casper: D4 uses the web-only edge `users/list` (channel-scoped) for channel members on `enterprise_is_restricted` and for the Integrations tab. It sits next to the decisions.md ban on `users.list`; it is a different endpoint, and members use the documented `conversations.members` first.
- Phase 8 · D3 `@` people beyond the users known locally come from the web-only edge `users/search` on `edgeapi.slack.com` · alt: local only (cache, channel members, DMs) · cost: none to drop; a new host carries the token in a JSON body.
- Phase 8 · T1a Edge `users/search` sends no `default_workspace` (the call takes only the scope id; the web client sends it when it has one) · alt: a team id parameter · cost: one parameter.
- Phase 8 · T1a The edge scope id is `enterprise_id` from userBoot's top level, then `team`, then `self.enterprise_user` (shapes unprobed), else the team id · alt: probe one place · cost: none. Not checkable with slack-live: a non-enterprise account, and the userBoot top level was hidden by the redaction.
- Phase 8 · T1a An edge base other than `https://edgeapi.slack.com` (or a loopback one for a loopback API base) and a scope id that is not alphanumeric fail as `Error::Unsupported` before any request · alt: a new error variant · cost: one variant and its match arms.
- Phase 8 · T1a Received rich text drops Slack's read-only style flags (`highlight`, `client_highlight`, `unlink`) and any `style` on user, channel, group and broadcast elements; unknown elements are kept whole · alt: keep every unknown field · cost: a catch-all map per element.
- Phase 8 · T1a `schedule_blocks` takes the text Slack derived from its reply and leaves it empty when the reply has none · alt: a plain text fallback built from the blocks · cost: a converter in slack-api.
- Phase 8 · T1b `conversations.members` is sent without `limit` (Slack's default page of 100) and `conversations.setTopic` without the web client's `reason`; a `dnd_updated` without `dnd_status` is dropped, `dnd_updated_user` (others) stays unknown · alt: `limit=200`, the web client's extra params · cost: one parameter each. Shape confirmed live 2026-12-20 (`members[]`, `next_cursor`).
- Phase 8 · T2a Drafts start with an invisible U+0001 mark and escape literal markers with a backslash, so every unescaped marker is markup (a style may change inside a word); a draft without the mark is pre-rich-text plain text and loads as those lines unchanged · alt: no mark, old drafts read as mrkdwn (a typed `*x*` turns bold) · cost: one constant and the plain branch.
- Phase 8 · T2a Unknown elements (`Other`) go into a draft as their fallback text, not kept whole · alt: an escaped JSON token in the draft · cost: a token kind in both draft converters.
- Phase 8 · T2a The document keeps one paragraph or quote per line and one code block per block; `to_blocks` joins neighbouring paragraph lines into one section and quote lines into one quote with `\n`, drops leading and trailing blank paragraphs, and drops a code block's `border` (a code block in a quote) · alt: blocks one to one with sections · cost: the join in `to_blocks` and `from_blocks`.
- Phase 8 · T2a An ordered list's `offset` is worked out: it continues the last list at its indent since the run of lists began (a shallower list resets deeper counts), and a list that starts a count keeps its own offset · alt: pass the document's offset through · cost: one function.
- Phase 8 · T2a `to_mrkdwn` writes quote lines as `&gt; `, nested items as `• ` or `N. ` after four spaces per indent, and puts a run's edge whitespace outside its markers; it takes no name lookup since every mention is an id token · alt: Slack's `◦` and `▪` for nested bullets, the plan's `names` parameter · cost: one line each.
- Phase 8 · T2a `from_mrkdwn` reads `:name:` as an emoji when the name is standard or holds a letter (so `10:30:00` stays text), reads `• `, `◦ `, `▪ ` and `N. ` lines as lists and `>` or `&gt;` lines as quotes · alt: only names known locally · cost: a custom emoji parameter.
- Phase 8 · D1 Send, edit, retry and schedule as `rich_text` blocks with `client_msg_id` and no `text`, as the web client does; this is the documented choice the scope asked for · alt: mrkdwn `text` with `<@U..>` tokens (documented, lossy: no underline, lists or skin tones) · cost: one converter swap in core. Partly confirmed live 2026-12-20: `chat.postMessage` and `chat.update` with blocks and no text are accepted; `client_msg_id` untested (slack-live refuses it); scheduling fails, see Live validation.
- Phase 8 · D2 Drafts keep storing text: the document is saved as its draft text (T2a: a U+0001 mark, mrkdwn with literal markers backslash-escaped) and parsed back, so a draft loses underline only; mentions and emoji survive as tokens · alt: a blocks JSON column (needs a real migration of the drafts table) · cost: a migration.
- Phase 8 · T2b The text commands (`Send`, `Edit`, `Schedule`, `OpenDmAndSend`) keep sending text until T3a moves the app to the `Doc` ones; both share one send, edit, retry, files and schedule path that branches on text or document. Routing text through `Doc::from_mrkdwn` would change what the app sends today (blocks, and markup read differently) · alt: convert the text commands now · cost: deleting the text variants once the app has moved.
- Phase 8 · T2b `client_msg_id` is a UUID v4 made from std's randomly keyed hasher, no new dependency · alt: the `uuid` crate · cost: one function.
- Phase 8 · T2b An echo carrying a `client_msg_id` never takes a pending document row sent with another id; the text and oldest-row fallbacks apply only when one side has no id · alt: text fallback for every row · cost: one condition.
- Phase 8 · T2b A failed send with files and a scheduled composer clear carry the `Doc` (`doc`) beside `text`, which holds its draft text · alt: the draft text only (loses underline) · cost: one field each.
- Phase 8 · T2b The message row carries `edit_doc` (from the cached `rich_text` blocks, else `from_mrkdwn` of the text) for your own messages, built with the row · alt: build it on demand when an edit opens · cost: a parse per own row per view.
- Phase 8 · T2b An edit event with new text and no blocks clears the cached `rich_text` and the drawn blocks with their controls, a text edit sends none, and a blocks schedule Slack answers without text shows the mrkdwn until the list reloads · alt: keep the old blocks · cost: one branch each.
- Phase 8 · T2a A custom emoji is sent by name only, its tone dropped (the reference; T1a's fixture shows a custom emoji with `skin_tone`) · alt: keep `skin_tone` on custom emoji · cost: one branch.
- Phase 8 · T2a `plain_len` counts a mention, emoji or unknown element as one char, a link as its label, and one char between blocks and list items · alt: the length of `to_mrkdwn` · cost: one function.
- Phase 8 · T3a D14 A standard emoji from the picker is a pill showing its glyph (id `emoji:<name>:<tone>`), a custom one a `:name:` pill · alt: insert `:name:` text · cost: the pill id carries the name so the document keeps `Inline::Emoji`.
- Phase 8 · T3a User, channel and group pills show their id (`@U1`, `#C1`) because the field has no name lookup yet; the document keeps the id · alt: pass a name lookup into the mapping · cost: T4 and T5 supply names and only change the label.
- Phase 8 · T3a Link, paragraph styles and the divider block of the strip render disabled until their tasks (link T3b, headings out of scope) · alt: hide them · cost: none, the strip keeps Slack's layout. Superseded: link works, and paragraph styles and the divider are removed from the strip.
- Phase 8 · T3a Cmd+Shift+F replaces the whole field with `Doc::from_mrkdwn` of its text, so marks and pills already in it are read back as plain mrkdwn · alt: convert only the plain runs · cost: a merge pass in the mapping.
- Phase 8 · T3a Enter in a list or quote line is Rune's new line (Slack does the same); send is Enter on a plain line or the Send button · alt: Cmd+Enter always sends · cost: a key rule over Rune's own.
- Phase 8 · T3a A Shift+Enter line break is read as a new paragraph in the document (core joins paragraphs with a line break) · alt: keep soft breaks inside one paragraph · cost: a text node with a line break per soft break.
- Phase 8 · T3a Elements this client does not edit (`Inline::Other`, `DocBlock::Other`) are pills with a JSON id and the label `[unsupported]` · alt: drop them · cost: none, an edit keeps them.
- Phase 8 · T3b Cmd+Shift+F now reads only the plain runs as markdown (core `Doc::apply_markdown`): neighbouring plain lines are read as one text so lists, quotes and fences span lines; in a line that also holds a mark, link or mention each plain run converts alone, so a marker pair split by a mention stays as typed · alt: convert the whole field text as T3a did (loses marks and pills) · cost: none.
- Phase 8 · T3b The link dialog's Link field takes `example.com/a` and saves `https://example.com/a` (core `link_url`: a scheme is added; whitespace, no dot and no `localhost` are refused and Save stays disabled); an empty Text field takes the address as its text · alt: save the text as typed · cost: one function.
- Phase 8 · T3b When the link's range holds a mention or emoji pill, the dialog shows the Text field at half opacity and read-only (as the reference's embeds rule) and saves the link over the range unchanged · alt: let the text be edited and drop the pills · cost: lost mentions.
- Phase 8 · T3b A paste of one `http`, `https` or `mailto` address over a selection links the selection (core `pasted_url`); with no selection it pastes as text. HTML paste uses Rune's `paste_html` (marks, lists and links kept, headings and rules become paragraphs, mention spans and colours dropped) and wins over the plain text · alt: strip the HTML to plain text · cost: none.
- Phase 8 · T3b Typed markdown converts only on a typed or IME edit that closes a pair (`Tx::input_cause`), never on paste, deletion, undo or inside code; the caret ends after the styled text with that style off · alt: convert on any edit that ends in a marker · cost: false conversions after Backspace.
- Phase 8 · T3b The caret just after the last character of a link is not "on" it (Rune drops the link from the typing style there, so typing leaves the link): Edit link opens with the caret inside the link or a selection in it · alt: count the end as on the link · cost: typing at the end would extend the link.
- Phase 8 · T3b List keys are Rune's own and only pinned by tests: Enter continues a list item, Enter on an empty item turns it into a paragraph (a second Enter sends), Tab and Shift+Tab indent and outdent to Rune's maximum level · alt: app-side key handling · cost: logic in app.
- Phase 8 · T4 The core owns the data, the app owns one `Autocomplete` per composer: the view carries an `AcData` snapshot (`ViewState::autocomplete`) and the search answer (`autocomplete_search`); the app feeds text and caret and draws rows · alt: the core holds each composer's list state and the app sends keys as commands · cost: a command per key and a view field per list.
- Phase 8 · T4 Channel members for "members first" and "Not in channel" are you and everyone who posted in the loaded messages and thread (a DM's two, a group DM's members); the real member list comes with T8 · alt: `conversations.members` per open channel · cost: a call per open and a paged load.
- Phase 8 · T4 `@` rows run: conversation members, user groups, `@here`, `@channel`, `@everyone` (only in #general), other known people, then the search's people; each by match (exact, prefix, word start) then name; at most 25 · alt: broadcasts last · cost: one reorder; they would fall off the 25 in a big workspace.
- Phase 8 · T4 Remote people stay in the list while the typed query still matches them locally, and show whole for the query they answer; a person the search returns joins the users cache (and the SQLite users table) · alt: drop them on the next keystroke, keep them in memory only · cost: a flicker of rows, or names the pills cannot show.
- Phase 8 · T4 `preferred_skin_tone` reads a number 1 to 6, `skin-tone-N` or the modifier's hex; 1 is the default yellow (no tone), 2 to 6 apply · alt: read 1 as light · cost: one branch. The pref is read with the quick reaction prefs at each sync.
- Phase 8 · T4 "Frequent first" is the three quick reaction chips (frecency) ahead of the other matches; the others keep `search_emoji`'s order · alt: the whole frecency list · cost: keep every frecency name in the model.
- Phase 8 · T4 `#` lists the sidebar's channels plus the public channels the browser loaded (members first, then others, archived last); nothing is fetched for it · alt: edge `channels/search` or `search.modules.channels` · cost: a call per query.
- Phase 8 · T4 A closed list (Esc) stays closed for that trigger until it goes away; a miss closes `@` and `#` lists but the search still runs and can reopen them · alt: closed for good on a miss · cost: remote-only matches would never show.
- Phase 8 · T4 User groups load at each sync and on any `subteam_*` event with members (`include_users=true`, also for T10a); a failed read keeps the groups held, and a pill shows `@handle` once they load · alt: lazy on the first `@` · cost: a call at sync.
- Phase 8 · T4 Demo: groups `design` (with you) and `oncall`, tone pref `3`, edge search over four people the workspace never loads (Ritchie, Liskov, Kay, Knuth) and its own users.
- Phase 8 · D6 (T6) Built-ins run locally with documented calls: `/me` (`chat.meMessage`), `/shrug` (appends ¯\_(ツ)_/¯ and sends), `/away` (toggles `users.setPresence`), `/status` (no text opens Set status, `clear` clears, `:emoji: text` sets; the built-in wins over the command list), `/dnd <n> minutes|hours` and `/dnd off` (`dnd.*`), `/mute`, `/leave`, `/invite`, `/topic`; `/remind` and every other command go through `chat.command`, so Slack's server parses `/remind` and files the reminder where Slack does · alt: parse `/remind` locally into `saved.add` (needs a message to attach the reminder to) · cost: a time grammar plus a carrier message. Flagged for Casper (his scope says "via Later").
- Phase 8 · D7 (T6) Command replies and gateway ephemerals are in memory only and gone after a restart · alt: persist them · cost: a table.
- Phase 8 · T6 The reference has Slack's error codes but not its exact copy, so the command errors are plain sentences naming the command as typed (`Sorry, /x is not a valid command.`, `/x can't be used in threads.`, `/x failed with the error "code".`) · alt: Slack's exact strings once seen · cost: one file (`slash/errors.rs`).
- Phase 8 · T6 A command with no loaded entry runs under its typed word, lowercase, with its slash; a listed one under its listed name. `SlashAction::Remote` has no `app_id` (the API type `SlashCommand` and `chat_command` carry none) · alt: add `app_id` to both · cost: two fields.
- Phase 8 · T6 The 30 s "unknown" rule applies only to names the loaded list lacks, so a command Slack just installed is never blocked by an older answer · alt: block any name · cost: one branch.
- Phase 8 · T6 `/me`, `/topic` without text and `/invite` without people (or with typed names) show `Usage: /x ...` from the built-in list, and no call is made · alt: send and show Slack's error · cost: a call that fails.
- Phase 8 · T6 `/dnd` takes 1 minute to 24 hours; longer or other forms go to Slack · alt: no cap · cost: none.
- Phase 8 · T6 `/away` shows your presence at once and puts it back when Slack refuses; the other built-ins' calls show nothing on success (their own surfaces, the zzz badge and the mute dot, follow later) and an error row on failure · alt: confirmation rows · cost: copy.
- Phase 8 · T6 `/mute` goes through `sync/mute.rs::set_muted` (optimistic in `Model.muted`'s `all_notifications_prefs` list, `users.prefs.setNotifications name=muted`, sync false, toast on refusal) for T10a to reuse · alt: T10a's own writer · cost: one function.
- Phase 8 · T6 `ViewState::ephemerals` holds the open conversation's rows (threaded ones carry their `thread`, the app picks); `open_status_seq` tells the app to open the Set status modal once per new value · alt: a command channel to the app · cost: a callback.
- Phase 8 · T6 Demo: commands `/giphy` (a preview with working buttons; nothing is posted) and `/poll` (a fixed reply naming the demo), and `/me` posts the text as a plain message.
- Phase 8 · T7 An ephemeral is built as a message row in core when the view is built (`EphemeralRow.message`), so the app draws it as any message, with names resolved · alt: parse in the app with a no-name lookup · cost: none to keep; a field on the row.
- Phase 8 · T7 "Dismiss message" stays on its own line under the text: the message content is block elements, so an inline end-of-text link needs a Rune inline child · alt: append it to the last paragraph's inline run · cost: a change in the shared content path.
- Phase 8 · T7 Dismiss removes the row from the app's view at once and then sends `DismissEphemeral` · alt: wait for the core's next view · cost: a few lines in the app; the next publish agrees.
- Phase 8 · T7 `/status` opens the Set status modal from the view's `open_status_seq`, and the modal field takes the focus when it mounts · alt: a command result channel · cost: a core API change.
- Phase 8 · D4 (T8) Members: documented `conversations.members` with names from the users cache and `users.info`; on `enterprise_is_restricted` the web-only edge `users/list` (channel-scoped; not the banned `users.list`); Integrations: edge `users/list` with `filter=apps`, no `bots.info` fallback (a failure shows the inline error line) · alt: no Integrations tab and no fallback · cost: one call; flagged for Casper.
- Phase 8 · D5 (T8) Remove from channel is offered to workspace admins and owners, the channel creator, and in private channels to every member; never for yourself, in #general, in a DM or when archived (no kick permission name is known); a refusal toasts Slack's reason · alt: always offer and let Slack refuse · cost: one rule (`details/perms.rs`).
- Phase 8 · D8 (T8) Rename checks the name locally (lowercase, no leading `#`, spaces to `-`, Slack's copy) and shows `name_taken` and the other codes from the save; the row changes once Slack accepts; no 500 ms server check (`validate=true` is unprobed and might rename) · alt: the live check · cost: one call.
- Phase 8 · T8 Whether you are a workspace admin or owner comes from `client.userBoot`'s self user (`is_admin`, `is_owner`, new on `slack_api::User`, not cached), read at each sync · alt: `users.info` of yourself · cost: one call.
- Phase 8 · T8 Facts (topic, description, creator, archived, you in it, people) are kept in memory per conversation; a channel's `conversations.info` is read once when it opens (the header topic) and again on each open of its details and on a `channel_topic` or `channel_purpose` message, which is refetched and not parsed · alt: parse the message text, or cache in SQLite · cost: one call per change, or a migration.
- Phase 8 · T8 Permissions: `permissions.info` once per open for `RENAME_CHANNEL` and `ARCHIVE_CHANNEL`; no archive for a DM, #general, an org-required, an archived or a non-member (admins excepted) channel; if the call fails the creator and admins may rename and archive; leave is allowed unless #general, org-required or you are not in it (an archived channel can be left); topic edits need an unarchived channel you are in or admin · alt: trust Slack only · cost: none.
- Phase 8 · T8 The member list loads on its tab (not on open), up to 50 pages, shows at once with the people known and names fill in; the query matches name, real name or handle (any case, trimmed) and the count stays the channel's; invite adds on success, remove and topic edits show at once and revert with a toast · alt: load with the details, filter in the app · cost: a call per open.
- Phase 8 · T8 A rename or other refusal shows as `DetailsView::error` while the modal shows that conversation, else as a toast; `Command::Leave` is reused from the sidebar and closes the open details; `notify` is an empty `ChannelBell` until T10a fills it · alt: toasts only · cost: none.
- Phase 8 · T8 People the details loaded count as channel members in the composer lists (`ac_members`), so `@` shows them first before anyone posted · alt: posters only · cost: none.
- Phase 8 · T8 Demo: every channel has all six people (private ones four), two apps (GitHub, Giphy), all permissions, creator Ada on 2025-05-17; edits live in memory and a rename also changes the demo store · alt: fixed data · cost: none.
- For Casper: D10 adds a third global level, Nothing, which silences every desktop notification including DMs. Slack's current Preferences shows only Everything and Mentions and direct messages, and reads `nothing` as mentions for the desktop level.
- Phase 8 · D9 Notification prefs are read from `client.userBoot` at boot and then from `users.prefs.get` at each sync (that read replaces the boot values; `pref_change` replaces one pref); written with web-only `users.prefs.setNotifications` (channel `desktop` with `sync=true` so mobile follows, as Slack does when mobile is unset; global level, keywords, mute), DND schedule with `users.prefs.set`; re-read after a write · alt: none documented · cost: none.
- Phase 8 · D10 Three global levels as the scope asks: Everything, Mentions and direct messages, Nothing; Nothing silences every desktop notification including DMs (Slack's current Preferences shows only the first two) · alt: two levels, Nothing read as mentions · cost: one radio and one branch.
- Phase 8 · D12 "Mute all sounds from Slack" (`mute_sounds`) turns the system notification sound off; no message sound choice · alt: a sound picker · cost: bundled sounds.
- Phase 8 · D15 Own user group mentions come from documented `usergroups.list include_users=true` (membership found locally), not web-only `usergroups.membership` · alt: the web-only call · cost: none.
- Phase 8 · T10a The prefs read at each sync is the quick reaction `users.prefs.get` call with the notification prefs added (one call); boot's values apply only when no read or `pref_change` came since the sync began, and a read also replaces the mute lists it carries · alt: a second call · cost: none.
- Phase 8 · T10a A channel at Everything notifies top-level messages and broadcasts; its thread replies notify only as at Mentions (you, your groups, a broadcast or a keyword). DMs notify every message, replies included · alt: every reply too · cost: one condition.
- The confirm before `@channel`, `@everyone` or `@here` (`send_check.rs`) covers composer sends only: scheduling needs the same check when it is turned on.
- Phase 8 · T10a A temporary mute silences notifications and shows on the bell ("Muted until 14:30", "Muted until tomorrow at 09:00"); the sidebar row does not dim for it · alt: draw it as muted · cost: one check in the sidebar.
- Phase 8 · T10a A channel level write sends `sync=false` when the channel has its own mobile level that differs, so Slack does not answer `cannot_sync` · alt: always `sync=true` · cost: one field.
- Phase 8 · T10a Keywords match whole words in any case in the plain text (mentions shown as names); rows carry them as `keyword_hits` (span index, byte range) on plain text spans only, not code, links or mentions; a refused keyword write reverts to the keywords in force · alt: highlight inside links and code · cost: one filter.
- Phase 8 · T10a Demo: global Mentions, the threads channel (#general) at Everything, the muted channel in both `muted_channels` and `all_notifications_prefs`, the keyword "release", sounds on; writes change the served prefs in memory · alt: fixed prefs · cost: none.
- Phase 8 · D11 Pause notifications rows: 30 minutes, 1 hour, 2 hours, Until tomorrow (the schedule's end, else 09:00), Until next week (Monday at that time), Custom (the phase 7 date and time modal) · alt: Slack's live list (unconfirmed) · cost: one function.
- Phase 8 · T10b The schedule is read per calendar day on the user's wall clock (their Slack `tz`, else the system zone): held from `dnd_start_hour` to `dnd_end_hour` (crossing midnight when the start is later), Weekdays holds all of Saturday and Sunday, a custom day is `all_day` (held), `disabled` (never held) or `partial` (held from `dnd_after_<day>` to `dnd_before_<day>`); equal start and end hold nothing · alt: trust only `dnd.info`'s next window · cost: one function.
- Phase 8 · T10b `dnd.info`'s next window decides only until a schedule pref was read; a snooze on without an end is indefinite; a `dnd.setSnooze` answer without the snooze keeps the optimistic end · alt: always merge the window · cost: one branch.
- Phase 8 · T10b `DndSchedule` keeps the custom days in `week` whatever `days` is (`Days::Custom` carries no array, unlike the plan), so per day prefs that arrive before `dnd_days` are kept and the editor shows them again; `to_prefs` writes every schedule pref, custom days included · alt: the plan's `Custom([DaySchedule; 7])` · cost: one field.
- Phase 8 · T10b Defaults before Slack's schedule is read: off, every day, 22:00 to 08:00; the editor's times are every half hour with "Midnight" (0:00) first; until "Until tomorrow" or "Until next week" falls in a skipped hour it moves an hour on · alt: none · cost: none.
- Phase 8 · T10b `/dnd` runs through the same snooze and resume as the menu (shown at once, put back on a refusal) and keeps its error as an ephemeral row; the menu commands toast instead · alt: toasts for both · cost: none.
- Phase 8 · T10b The minute tick also publishes when Do Not Disturb starts or ends, so the zzz badge follows the schedule without an event · alt: wait for the next publish · cost: one check a minute.
- Phase 8 · T10b Demo: the schedule is Weekdays, 22:00 to 08:00, saved with `dnd_enabled` off, so demo notifications (the `demo_live` test) and the first view snap (the zzz badge, T11a) do not depend on the day and hour; no snooze at start; snooze, resume and schedule writes are served in memory · alt: the schedule on (badge and silence on demo nights and weekends) · cost: one pref.
- Phase 8 · T9a Members and Integrations tabs show disabled until T9b (their body would say nothing true yet) · alt: enabled tabs with a placeholder body · cost: two tab actions.
- Phase 8 · T9a Settings has no Message history or permission sections, only Channel name, Notifications, Leave and Archive, and no Change to a private channel (out of scope) · alt: drawn disabled · cost: rows.
- Phase 8 · T9a The details header buttons are Star (working) and the bell (disabled until T11a); no Huddle or Call button · alt: none · cost: none.
- Phase 8 · T9a Notifications radios are All new posts, Just mentions and Mute and hide; Mute toggles, a level click on a muted channel unmutes first; `Level::Nothing` without mute checks no row · alt: a fourth row · cost: one row.
- Phase 8 · T9a A DM's About shows only the person's local time (no View full profile, no Add people row, no topic) and core's `DetailsView.peer` carries its avatar, presence and local time · alt: build the rows when the picker exists (T9b) · cost: two rows.
- Phase 8 · T9a Edit dialogs reuse `form_modal` (new `hint`, `allow_empty`, `require_change`) stacked on the details; Cmd+Shift+I and the header name replace the old header menu, whose Leave moved into About and Settings · alt: a separate dialog module · cost: a file.
- Phase 8 · T9a The rename form closes when the title changes and shows core's refusal under the field; the details modal is 580 wide at a fixed height (window less 136, up to 765) with a scrolling body · alt: height from content · cost: a measure pass.
- Phase 8 · Bell menu level rows have no description line (Slack shows one under Just mentions) · alt: a two-line menu row in menu.rs · cost: a menu row variant
- Phase 8 · Bell menu marks the level with a check, not a radio · alt: a radio glyph in menu.rs · cost: a menu row variant

## Phase 9 defaults

Casper: "Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."

- For Casper: #54 (Also send to channel with files) needs the web-only `files.share`, a lasting choice, so it was left open. Recommendation: allow `files.share` for thread broadcasts with files. Done 2026-12-20 (phase 10 T5).
- Phase 9 · Own `scripts/package` (plist template, hdiutil) · alt: cargo-bundle or create-dmg · cost: a script to keep.
- Phase 9 · DMG is for the build machine's arch (arm64 on macos-latest) · alt: universal via lipo · cost: double CI build time.
- Phase 9 · Windows zip and Linux tar.gz, no MSI, AppImage or Flatpak, no Windows exe icon · alt: real installers · cost: packaging work per platform.
- Phase 9 · release.yml makes a draft release on a `v*` tag; workflow_dispatch builds artifacts only · alt: publish directly · cost: one manual publish click.
- Phase 9 · Bundle id `be.verswijvelt.rusty-slack` · alt: another id · cost: changing it later resets Keychain access and notification settings. Changed to `be.casperverswijvelt.rustyslack` 2026-12-23 (docs/decisions.md).
- Phase 9 · Hardened runtime signed with no entitlements · alt: add entitlements as needed · cost: a feature may need one later.
- Phase 9 · Release job has no build cache and publishes SHA256SUMS · alt: cache the build · cost: slower release builds.
- Phase 9 · New UI (bookmarks More, scheduled editor) built to Slack's pattern without a mockup round; Casper judges it at the live check · alt: mockup first · cost: possible rework.
- Phase 9 · #47 grace window 120 s kept in memory · alt: a store column · cost: a schema bump.
- Phase 9 · #51 `snooze_gen` counter on Model · alt: none · cost: one field.
- Phase 9 · #52 `@` trigger capped at 24 chars (deleting back revives it); a spaced query closes only when no local match and its own search answer is empty · alt: no cap · cost: a long query may close the popover.
- Phase 9 · #42 bookmark events coalesce per channel, one fetch 500 ms after the first · alt: fetch per event · cost: up to 500 ms delay.
- Phase 9 · #43 `http://` on slack.com, slack-edge.com, slack-files.com and subdomains upgraded to https before r7, host lowercased · alt: leave as is · cost: one rule.
- Phase 9 · #49 core marks a media key Loading when the ask is sent · alt: mark on answer · cost: none.
- Phase 9 · #55 bell glyphs: plain, bell with `@` ring, bell with slash · alt: Slack's exact glyphs · cost: art.
- Phase 9 · #56 Dismiss gap 8 px, unmeasured · alt: measure against Slack · cost: one check.
- Phase 9 · #57 list border and offset restored by matching lists in order within style and indent · alt: ids per list · cost: a model change.
- Phase 9 · #40 More menu shows link or file marks (not favicons), closes when bookmarks change, 320 high and scrolls · alt: favicons · cost: fetching icons.
- Phase 9 · #41 edit keeps post_at, creates the new message before deleting the old (a failed delete leaves both and says so), inline editor instead of a modal, first Up or Down highlights the current row, Esc cancels even when focus left the field · alt: delete first, modal · cost: a duplicate on a failed delete.
- Phase 9 · check-snap measures continuation pitch over the last author's lines and the strip height from the icon centre line · alt: whole list · cost: none.
- Phase 9 · Test length rule allowlists the eight core files plus slack-api client.rs, gateway.rs and store/tests/store.rs (issue #60) · alt: split the files · cost: long files stay.
- Phase 9 · slack-api retries a rate-limited call once only when Slack's `Retry-After` is within the client's cap (60 s in the app); a longer one fails at once with `RateLimited`, which sync handles as any rate limit (offline with a cache, else a plain error) · alt: retry early after the cap, as before · cost: one guard in `call` and `edge_call`.

## Phase 10 defaults

Casper was away: defaults taken, to go over when he is back.

- Phase 10 · D1 #54: `files.share` (web-only, unprobed) for thread broadcasts with files, after a channel-less `completeUploadExternal`; share is called right away, not after `file_created` · alt: none without it · cost: if the shape is wrong the broadcast-with-files path fails with the send error (text and files kept) until fixed.
- Phase 10 · D2 Update check: GitHub `releases/latest` at launch and every 24 h, on by default, no opt-out setting (env `RUSTY_SLACK_NO_UPDATE_CHECK` only), dismiss lasts for the run, off in demo · alt: a Preferences toggle · cost: one anonymous GitHub request a day; reversible.
- Phase 10 · D3 Update notice sits in the message pane banner slot, below offline, error and connecting in priority · alt: a global bar · cost: none.
- Phase 10 · D4 #62: an unknown thread for a scheduled message refuses with a toast instead of reading the thread from Slack; top level is recorded with `""` · alt: read the thread (a new web-only read) · cost: every top-level message scheduled before this version, or after a cache drop, must be edited in Slack.
- Phase 10 · D5 #63: a read mark waits the full Retry-After, replaced by any newer wish but never retried early · alt: retry early · cost: a longer wait.
- Phase 10 · D6 #64: a rate-limited catch-up stays connected and retries once after Retry-After; a second limit gives up quietly · alt: show offline · cost: a missed catch-up until the next event.
- Phase 10 · D7 #26 not built: it needs a live probe of `users.prefs.get` and `users.channelSections.list` first; labelled `needs-live-slack` · alt: build from the reference · cost: a feature waits.
- Phase 10 · D8 Increase Contrast raises borders, secondary text and focus rings only (WCAG 4.5:1 text, 3:1 borders); disabled opacity and custom sidebar palettes unchanged · alt: a full high-contrast theme · cost: some tokens stay low contrast.
- Phase 10 · D9 Scheduled messages whose thread is unknown show Edit, Reschedule and Send now disabled, with the refusal toast as a backstop · alt: toast only · cost: none.
- Phase 10 · D10 Sidebar and thread are Rune SplitView `region` landmarks (Rune fixes the pane role), not navigation and complementary; F6 order unchanged · alt: patch Rune · cost: VoiceOver reads them as regions.
- Phase 10 · Rune element pool: per-frame growth in headless runs comes from Rune's `ElPool`, which is bounded and trimmed at rest, not a leak; real-window behaviour at rest not measured.
- Phase 10 · `rt.elements()` (ElementInfo) exposes neither the live-region setting nor `has_popup`, so those are unchecked headlessly.

## App actions defaults (#103)

All but the last wait for `APP_ACTIONS_AVAILABLE`.

- App actions · While one use of a message is on its way, all controls of that message are disabled · alt: only the used one · cost: one condition.
- App actions · A pressed button stays busy until the app edits the message, or 5 s · alt: free at Slack's ok · cost: one constant, but a double press gets easy.
- App actions · A failed use puts the old choice back and shows a toast, without a retry button · alt: offer a retry · cost: small, but an app may run twice.
- App actions · A multi select sends once, when its menu closes · alt: at each pick, as Slack documents · cost: small, more runs of the app.
- App actions · A link button only opens its link, the app is not told · alt: also send the press (L17 of the live check shows what Slack does) · cost: small.
- App actions · A people menu leaves out bots; a conversation menu lists no people without a DM and does not hide shared channels when the app asks · alt: Slack's full lists · cost: core must learn which channels are shared.
- App actions · A date or time is sent at the pick, a date-time at "Set"; a typed date without a year that has passed means next year · alt: always confirm with a button · cost: small.
- App actions · A rate-limited slash command is not sent again: it fails and the draft comes back · alt: wait and resend, as before · cost: one call, but an app may run twice.

## Phase 10 live check

1. Thread reply with a file and "Also send to channel" checked: it posts in the thread and the channel (`files.share` is unprobed).
2. Update notice: only shows when a newer GitHub release is published. `RUSTY_SLACK_DEMO_UPDATE=0.2.0 scripts/run --demo` shows it.
3. VoiceOver pass over the rail, sidebar, messages, composer, a dialog and a toast.
4. F6 and Shift+F6 order, and Tab order inside each section.
5. Increase Contrast on and off (System Settings, Accessibility, Display).
6. Edit a scheduled message that is an older top-level one (D4): it is disabled or refuses with a toast.

## Phase 9 live check

1. Install from the DMG (`scripts/package`, or the release workflow artifact) and open it the Gatekeeper way in docs/release.md.
2. Sign in from the installed app. The helper inside the bundle opens.
3. The Dock and Finder show the icon.
4. Notifications post from the bundled app.
5. Edit a scheduled message, then use Up, Down and Enter on the Scheduled list.
6. A narrow channel with many bookmarks shows More.
7. The header bell shows the level.

## Phase 8 live check

Agents never touched your workspace, so the web-only shapes phase 8 uses are unprobed (`chat.command`, `client.appCommands`, edge `users/search` and `users/list`, `users.prefs.setNotifications`, `permissions.info`). A wrong shape shows as an error line or an empty list. Report what you see. Use `scripts/run` on your real account, and write only in a test channel or a DM with yourself: Live 2026-12-20: `client.appCommands` confirmed apart from `is_runnable_from_thread` (absent, so every command was refused in threads; fixed in this change).

1. Rich text: type bold, italic, underline, strike, inline code, a link, a bulleted and a numbered list, a quote and a code block (toolbar and Cmd+B, I, U). Send. Open the same message in Slack's own client: it looks the same. Edit it in Rusty Slack and check again.
2. Popovers: type @ and a few letters, # and a few letters, : and a few letters. Each opens a list. Arrow keys move, Enter or Tab accepts, Esc closes. @ finds people outside your recent DMs (edge search) and user groups. The accepted mention or channel shows as a pill and posts as a real mention.
3. Slash commands: /me, /shrug, /status, /dnd 30 minutes and /dnd off work. /remind me to test in 2 minutes files a reminder and Slack's reply shows in the channel (it is local only and gone after a restart). A workspace command from your own workspace runs and shows its reply.
4. Details: click the channel name. About shows topic, description, managers and created date, and the edits (name, topic, description) save and show in Slack's other clients. Members lists people, with add and remove where you may. Integrations lists the apps. Settings opens notifications and leave.
5. Bell levels: in the header bell pick All messages, Just mentions and Muted for the test channel. Slack on your phone shows the same level for that channel, and changing it on the phone shows here.
6. Pause notifications: pause for 30 minutes from the bell menu. The zzz badge shows, and Slack on the phone shows Notifications paused. Resume clears both. Set a notification schedule in Preferences, Notifications: the phone shows it too.
7. Keyword highlight: add a keyword in Preferences, Notifications. A message containing it is highlighted in the list.
8. While paused, a message from someone else (or you from the phone in another channel) raises no system notification here. After Resume it does.

## Phase 7 live check

Agents never touched your workspace, so the web-only shapes phase 7 uses are unprobed (`files.getUploadURLExternal`, `chat.unfurl` hiding through `chat.deleteAttachment`, `users.profile.set`, `pins.*`, `bookmarks.*`, `chat.shareMessage`, `users.prefs.get`, `chat.scheduleMessage`, `chat.scheduledMessages.list`, `saved.add`). A wrong shape shows as an error line or toast on a write, or an empty view. Report what you see. Use `scripts/run` on your real account, and write only in a test channel or a DM with yourself: Live 2026-12-20: `pins.add`/`remove`, `saved.add` and `users.prefs.get` work; `chat.scheduleMessage` and `chat.scheduledMessages.list` fail with `not_allowed_token_type`; `files.getUploadURLExternal` untested (slack-live lacks it); `pins.list` and `bookmarks.list` items unverified (empty replies).

1. Upload: Cmd+O and pick a file. A file card appears in the composer with a remove X. Send. The message shows the file and it shows in Slack's other clients. Repeat with a PNG: it shows as a picture.
2. Drag a file onto the window, then paste an image from the clipboard (Cmd+V). Each adds a card or preview to the composer. Send both together.
3. Do 1 and 2 inside a thread. The files post as replies and the composer in the thread pane holds them.
4. Link unfurls: post a message with a public link. A preview card appears under it (title, text, image). Hover your message: a hide (X) control on the card removes the preview, also on the phone.
5. Click a name or avatar: the profile popover shows photo, name, title, local time and status. It opens to the right of the name.
6. Cmd+Shift+Y: set a status with an emoji, text and a clear-after (for example 30 minutes). Your status shows in the sidebar and next to your name in messages, and on the phone. Edit it, then clear it.
7. Status emoji appear next to other people's names in messages and the sidebar, where they have one.
8. Pin: focus a message and press P. A "pinned" mark shows, the header pins button counts it. Open the pinned list: the message is there. Press P again (or Unpin in the list): it goes.
9. Bookmarks bar: open a channel with bookmarks and see the chips under the header. Click one: the link opens in the browser. Add a link from the bar's add button (URL, optional name): a new chip shows, also in the web client.
10. Forward: focus a message and press F. Pick a destination (a DM with yourself) and add a note. Send. A toast offers "Open". The forwarded message shows as a card in the destination.
11. Copy link: More, Copy link. A toast confirms, and pasting gives a working Slack permalink (a reply's link opens the thread).
12. Quick reactions: hover a message. The three or more reactions you use most show first, then More. Click one: it adds. Click again: it removes.
13. Schedule: type text, click the chevron beside Send. Pick a menu row (for example Tomorrow at 9:00), or Custom time. The composer clears, the "1 scheduled message" note shows above it and the sidebar gets a Scheduled row with the count.
14. Scheduled list: open Scheduled. The row shows your name, the destination and the time. Reschedule (clock) moves it to a new time. Send now (send glyph) posts it and the row goes. Delete (trash) asks first, then removes it. Check the phone agrees.
15. Remind me: focus a message and press M, pick a time. It shows in Later with a "Due in ..." label and you get the reminder in Slack at that time.

## Phase 5 live check

Agents never touched your workspace, so every web-only API shape phase 5 uses is unprobed (`users.channelSections.*`, `users.prefs.set`, `saved.*`, `activity.*`, `messages.list`, `subscriptions.thread.*`). A wrong shape shows as the fallback sections (Channels and Direct messages only, Star, Move and New section disabled), or an empty view with an error line, or a toast on a write. Report what you see and the probe can be pointed at it. On your real account, with `scripts/run`, check each against your phone or the web client: Live 2026-12-20: `users.channelSections.list`, `saved.list`/`add`/`update`/`delete`, `activity.feed` and `subscriptions.thread.getView`/`mark` confirmed (Threads unread fixed in this change); `messages.list` inconclusive; `users.prefs.set` not run.

1. Sections: create, rename, move a channel in, star, unstar and delete one. Each shows on the phone and web client, and a change made there shows here.
2. Collapse a section, collapse all with Option-click on a header, restart: the collapse stays (it is local, so the phone is not changed). Unread rows stay in a collapsed section.
3. Sort Alphabetical and Recent activity from the header menu; the choice shows in Slack's other clients.
4. Unreads (Cmd+Shift+A): groups with the messages after your cursor, Esc on a group, Mark all read and Undo.
5. Threads (Cmd+Shift+T): unread first; opening one marks it read on the phone.
6. Activity (Cmd+Shift+M): the All, Mentions, Threads and Reactions filters, R toggles read (also on the phone), C clears; the rail badge.
7. Later: A saves a message, it shows on the phone; Remind me sets a due label ("Due in ..."), Complete removes it.
8. Files: the list loads and a click downloads to ~/Downloads.
9. Browse channels (Cmd+Shift+L): join and leave a test channel, check the sidebar and the phone.
10. Create a private test channel and open it.
11. Cmd+N: start a DM with one known person, then a group DM with two.
12. Mark unread: Option-click a message, U on a focused one and More, Mark unread: the "New" divider moves, the channel is unread on your phone. Then Shift+Esc: everything reads (watch the calls take a while), Undo within 10 s brings the unread state back, also on your phone.
13. Option+Up and Down move through the sidebar rows (try it from the composer); Option+Shift+Up and Down only unread rows.
14. Cmd+[ and Cmd+] step through where you have been.
15. Cmd+J in a channel with unreads scrolls to the "New" divider.

## Live check (deferred phase-close check)

Try these with your real account, on your Mac:

1. Scroll a long channel and the sidebar with the trackpad: smooth at 120 Hz? (Low Power Mode caps the Mac at 60 Hz.)
2. In a test channel or a DM with yourself: send, Shift+Enter for a new line, Up in the empty composer to edit the last message inline (Shift+Up focuses messages), delete with the confirm.
3. Open a thread from "N replies", reply, reply with "Also send to #channel" ticked, drag the pane edge, close with X and Cmd+.
4. Add and remove reactions by clicking pills, add one through the picker, insert an emoji into the composer.
5. Leave a channel with unreads, come back: the red "New" divider sits above the first unread; Esc marks read; the sidebar badge clears, also on your phone.
6. Scroll to the top of a long channel: older messages load and the view does not jump.
7. Have someone (or your phone) post, edit, react and reply in a thread: it shows live. Turn Wi-Fi off for 10 s: "Connecting to Slack" shows, then clears and missed messages appear.
8. Watch for any message showing twice or a "Not sent" row that Slack did receive.

## Phase 2 live check

On your real account, with `scripts/run`:

1. Avatars and inline images load. A file card downloads to ~/Downloads; a second download of the same file gets ` (1)`.
2. Custom emoji and an animated GIF show in text and reactions. The animation pauses when the window is hidden.
3. Unfocused, a DM and an @mention notify (the first post raises the macOS permission prompt; an unbundled build may post nothing). The open focused conversation does not. Clicking one opens its conversation.
4. Type a draft, quit, relaunch: the text is back and the channel row shows the pencil.
5. Cmd+K jumps to a conversation or person, recents first.
6. Cmd = / Cmd - / Cmd 0 zoom, and the zoom survives a restart.
7. Cmd , opens Preferences. Try each theme and a custom colour; the choice survives a restart.
8. Emoji picker: tabs jump to sections, the custom section shows, hovering shows the name.
9. Scroll a channel with many images at 120 Hz.

## Phase 3 live check

Agents never touched your workspace, so everything live below is unverified against real Slack.

1. Search with modifiers (`in:`, `from:`, `before:`, `has:`, quotes, `-`); Cmd+F, Cmd+G and Esc.
2. Jump from a result, including one 500+ messages back with no gap (Slack's history order is unprobed; the code handles both orders). The 2 s highlight hold and fade, and thread to thread now fading through. Order confirmed live 2026-12-20; one call per page now.
3. Two workspaces with a real second sign-in: switch with Cmd+1..9 and Ctrl+Tab, sign out, notifications from both.
4. Presence dots and the away ring; after a fresh launch, an already-active DM peer shows its dot without any presence change.
5. Typing both ways.
6. A muted channel: dimmed, no notification.
7. Windows and Linux smoke runs: build, sign in, store round-trip (`docs/platforms.md` lists what is unverified).

Follow-up issues: #9, #10, #11, #12, #13, #14, #15, #16, #17, #18, #19

- Phase 8 · T3a critique inline code in the composer has no border and a Rune default corner radius (reference: 1 border #1d1c1d21, radius 3); message rows keep radius 3 and no border · alt: draw it ourselves · cost: a Rune change (a code border and radius in `RichStyle`).
- Phase 8 · T3a critique composer quote bar keeps Rune's fixed 3 px width (reference 4) · alt: none in the app · cost: a Rune change (a quote bar width in `RichStyle`).
- Phase 8 · T3a critique composer code block has no 1 px side and top borders and no first-line radius 4, and one vertical padding (4) for top and bottom instead of 8 top and 0 bottom; dark fill is the "+" tile grey (#2e3034) because the box grey would hide it · alt: none in the app · cost: a Rune change (borders, per-side padding, radius in `CodeBlockStyle`).

- Phase 8 · T3b critique Code block text in the composer uses the inline code colour (Rune's `RichStyle.code_fg` colours both) · alt: body colour as Slack · cost: a Rune change to split the two
- Phase 8 · T5 The popover is a fixed 480 wide (`/`: 512), inside Slack's min and max, not sized to its content · alt: content width between the min and max · cost: Rune has no max width on a box found yet, so a measured text width in app.
- Phase 8 · T5 The `@` and `/` buttons put a space before the character when the caret follows text, so the trigger rules see it; `/` opens a list only at the field start (core's rule) · alt: disable `/` unless the field is empty · cost: one condition.
- Phase 8 · T5 The list follows text edits only: moving the caret with the arrow keys or a click does not reopen or close it · alt: update on caret moves too · cost: a Rune hook for caret changes.
- Phase 8 · T5 Selected row uses `accent_blue` (dark #0a77a7) and the `/` menu shows the same key help bar; the help bar sits on top, as its bottom rule says · alt: a dedicated token, no bar on `/` · cost: one token or one condition.
- Phase 8 · T9a critique The DM About tab has no Topic row · alt: Slack's DM topic row with Edit · cost: one row and a setTopic on an IM
- Phase 8 · Add people searches cached users only · alt: edge users/search as the @ popover · cost: one search request path in the picker
- Phase 8 · D13 No Advanced settings modal behind the bell menu; More options holds the temporary mutes and Edit default preferences · alt: the modal of switches · cost: a modal.
- Phase 8 · Notification schedule has an "Any time" option that turns it off (dnd_enabled false) · alt: Slack's current pane, which has no visible off · cost: one option row
- Navigation history · Back and Forward skip conversations you left; the Recent dropdown lists the last visited conversations, newest first, from the same visit list as the Cmd+K switcher; Cmd+[ and Cmd+] (Alt+Left and Alt+Right off macOS) and mouse buttons 4 and 5 step · alt: a full history list · cost: one more popover
- Memory · The decoded image budget (64 MB) counts `Image::decoded_bytes()` (every animation frame and mip), floored at width x height x 4; it counted only the first frame, so animated emoji and GIFs held up to their frame count times the budget (120 animated 128 px emoji of 30 frames: 236 MB held, 63 MB after) Animations over 4 MB decoded stream (two frames held), so one huge GIF stays bounded; stills keep Rune's 256 MiB decode limit so a large photo still shows; handles sharing a decode count once · alt: first-frame-only decode for emoji · cost: no animation. Bench: `memory_bench` `scroll_growth` (live heap by `malloc_zone_statistics`): a 10,000-message channel adds about 55 MB live while open and is freed on leaving; no growth per channel switch.
- App dialogs · Escape, Back and Cancel close the top dialog, the x the whole stack of that app · alt: the x closes one · cost: one flag.
- App dialogs · A click beside a dialog does nothing, so typed text stays · alt: close, as other modals · cost: one flag.
- App dialogs · Closing a filled-in form asks nothing · alt: a confirm · cost: one confirm.
- App dialogs · Focus goes to the first field, or to the first one with an error after a refused submit · alt: no focus on open · cost: small.
- App dialogs · Return in a one-line field submits (or sends the text when the app asks for that); in a long text it is a new line and Cmd+Return submits · alt: only Cmd+Return · cost: one condition.
- App dialogs · Radios that report each choice: arrows only move, Space chooses · alt: arrows choose, one press per step · cost: one flag.
- App dialogs · An optional field can be emptied: an x in the box of a menu or picker, "Clear" under radios. Not in the approved pictures · alt: no way back to empty · cost: remove two controls.
- App dialogs · Every link in a dialog opens in the browser, so the form stays, and mentions are plain · alt: open in the app and hide the dialog · cost: a way back to it.
- App dialogs · The space above the footer buttons is 9 pt less in the form than in the approved picture, the same in all states · alt: add the 9 pt · cost: one padding.

## Availability defaults

- Availability · D1 "Pause notifications" uses `dnd.setSnooze` for the minutes left until the status ends · alt: the unverified `status_is_dnd` on the status itself · cost: one field.
- Availability · D2 With "Don't clear" the pause is not offered, so "Vacationing" does not pause notifications as in Slack · alt: pause without an end · cost: an endless snooze call.
- Availability · D3 Clearing a status here ends the pause it started; clearing it in another client leaves the pause running · alt: end it on the event too · cost: one event branch.
- Availability · D4 The menu's words follow whether you set yourself away by hand, the dot follows what others see · alt: both follow the dot · cost: one condition.
- Availability · D5 Three recent statuses, so that "Pause notifications" stays in sight at 1200x800, kept on this computer, a chosen end stored as "Don't clear", no remove button · alt: Slack's own recents list · cost: web-only calls.
- Availability · D6 Hovering a status emoji shows plain text in our normal tooltip, no large emoji · alt: Slack's card with the emoji · cost: a tooltip of our own.
- Availability · D7 `/status` never pauses notifications · alt: a way to ask for it in the command · cost: syntax of our own.

## Search controls defaults

- Sort: shared by Messages and Files, kept while results are open, Most relevant again when they close; Oldest is offered · alt: one per tab, or remembered · cost: a field per tab or a setting.
- Chips: one person or place per chip, picking another replaces it (OR for repeats is undocumented) · alt: several · cost: a multi select, after the live check of two values.
- Date: presets Any time, Today, Yesterday, Last 7 days, Last 30 days, Last 3 months, plus On, Before and After · alt: also Last 12 months · cost: one line.
- Has: Link, File, Reaction, Pin and "In a thread" (`is:thread`); on Files the chip shows only when set, so results are never narrowed unseen · alt: always on Files · cost: one condition.
- Dates are written into the query as real dates, so "Today" is that day also tomorrow · alt: keep the preset · cost: state beside the query.
- Chip and sort changes are not kept in recent searches · alt: keep them · cost: one call.
- People: bots are not in the From list (typed `from:botname` works; it is sent as `from:@botname`, an undocumented form) and group DMs not in the In list (no documented form) · alt: list bots · cost: one filter.
- Left out: the file type filter, and "Only my channels" and "Exclude automations" on messages (no documented syntax; filtering pages locally would break totals and paging) · alt: filter locally · cost: wrong totals.
