# Small rest

Branch `small-rest`. Deleted before landing. Tests wait on conditions, never on elapsed time.
Out: anything that needs the real account, releases, refactors.

## A. Core: `+:emoji:`, dates in the edit box, search tab names
- [x] **`+:emoji:` never posts as text when alone in the box with a known emoji.** `plus_target` (core/src/composer_assist.rs:113): no message someone wrote among the loaded lines and older ones exist: `Unknown` (text kept, existing notice), and the same press asks for older messages (`Command::LoadOlder`), so a second press reacts. Nothing older either (empty conversation): text kept with a new notice "There is no message to react to yet". An unknown emoji still goes out as text.
  Tests: core plus_target: only joins with older = Unknown, only joins without older = the empty case, joins newest with a real message below = that message. App: Enter keeps the text, sends no message, asks for older, and reacts after the page arrived.
- [x] **Date in the edit box shows its text.** The pill of a rich text `date` element is labelled with what the message view shows (`date_token::span`, same zone and clock), else its fallback. The payload stays the element's JSON unchanged, so a save sends it back as it was. `stray_labels` (app/src/ui/richtext_edit.rs:281) must not take the date's words typed by hand for a dropped pill, nor lose a date. Deciding the label lives in slack-core.
  Tests: round trip of a message with a date plus an edit beside it gives the identical date element; label text; label without a format falls back; text equal to the label typed by hand stays text; screen reader name of the pill.
- [x] **Search tab not loaded yet asks with the new name.** core/src/search_state.rs:246-267 (`begin`): apply `still_named` before `start`, as :221 does. First reproduce with a test in search_state/name_tests.rs. Later pages of one search keep their pins on purpose.

## B. Notifications on this computer
- [ ] **Sound for the focused conversation**, off by default. Switch in Preferences, Notifications beside the sound choices (ui/prefs/notify_here.rs): "Play a sound for messages in the conversation you have open and focused". Stored in `NotifyChoices` with a serde default, old settings files still read. On: a message there (or in the open thread) that would have notified had it not been on screen plays its usual sound (direct, mention, other), with no notification. Muted conversations, levels, pause and schedule, own messages and "Mute all sounds" count as ever. "System default" sound: decide as the existing code plays it without a banner, else use our default tone; note the choice.
  Tests (core/notify): off = silent, on = sound only, mute, pause, own message, level mentions only, thread; settings read without the field.
- [ ] **Windows taskbar flash**, on by default, switch "Flash the taskbar button until you open the app" shown on Windows only (`cfg!(windows)` passed into a pure function so it is tested everywhere). Core decides: `flash(choice, posted_any, window_focused) -> bool`. App: `WindowHandle::request_attention(Some(Attention::Informational))` (tray only, until focused) through the handle ui/window.rs or badge.rs keeps, only on Windows. No new dependency.
  Tests: the decision table; the switch is in the list on Windows only; settings default.

## C. Joins by keyboard, rail, narrow and 200%
- [ ] **Collapsed joins: names by keyboard.** While the row has the message list's keyboard focus, the full names show (as the tooltip does on hover, or as a second line if the tooltip cannot be opened without a real focus). Reader: the row already says all names; keep it, add a test if none.
- [ ] **Rail.** At any window height no visible tab is cut by the + button: what does not fit whole goes under More if that exists for it, else the scroll area ends on a whole item. Still reachable by keyboard and scroll.
- [ ] **Snaps at 200% and narrow** in the repo: `scene_snaps` takes `RUSTY_SLACK_VARIANT=narrow|zoom200` (732x540; 1280x775 with the zoom stepped to 200%), documented in the file's header.
- [ ] Names of the joins, reply bar faces and dates right at 200% and narrow.

## D. Critique
- [ ] Snap the scenes with no narrow or zoom200 snap so far, a fresh critic lists cut, overlapping and unreachable things, fix wave.

## Defaults taken
Into docs/review-later.md with each task, lines that no longer hold replaced.
