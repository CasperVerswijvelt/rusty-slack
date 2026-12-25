# Issue batch 7

Goal: nine small fixes a user or the next developer runs into. No new screens. Branch `issues-7` (worktree issues-7); helper branch `issues-7-ui` (worktree issues-7-ui) merges into it.
Rule: reproduce first with a failing test or a measured snap. Not real: say so here, change nothing. Casper is away: take the cheapest default that follows the official client and log it below.

## Tasks
- [x] A1 Archived channels. Files: slack-core send paths (text, snippet 3ef7925f, voice and video clip, files, GIF, scheduled, retry of a failed message). One shared check in slack-core, used by every path; same refusal copy as snippets; nothing the user made (recording, draft, files) is lost on refusal. Tests: a table over send paths, each refused on an archived channel with nothing sent; recording kept.
- [x] A2 Sidebar sections, slack-core. A new section shows once whichever of the create reply and the realtime event comes first. A section deleted elsewhere stays gone when our own delete is refused; a refused delete of a section that still exists does restore it. Tests: both orders, both refusals.
- [x] A4 Files search, slack-core. Deleting a listed file before "load more" skips no result. Page-number paging: refetch the page the shift affects and drop duplicates by file id. Test: delete then load more returns every remaining file once.
- [x] B3 Rebuilds while scrolling past pictures: lists under 700 pt, threads, and while a placeholder fades (wide list: b1d1093). Extend `scrolling_past_pictures_only_mounts_rows` with those cases; count rebuilds, no times.
- [x] B5 Snippet card: the file name in a very narrow thread uses the space there is (secondary parts give way first). Snap at the narrowest thread, both themes.
- [x] B6 `jump-channel` snap scene: tinted row 39 px below centre. Find whether the app's jump or the scene is off, fix the cause. Test if it is the app: jumped row centred within 1 px when the list has room both ways.
- [x] B7 Growth stack warning at crates/app/src/ui/messages.rs about line 283: remove the cause, not the warning. Only Rune can remove it: its growth stack counts trailing padding while the newest item still grows. Nothing changed.
- [x] C8 After merging test-binaries: split crates/app/src/ui/state.rs, crates/core command.rs and state.rs by concern, moves only, own commit.
- [ ] D9 docs/review-later.md: drop done, outdated, double; group by area; shorten; lose no default not yet judged. Issues #128, #106, #133: strike what is fixed.
- [ ] Close: review, delete this file, land.

## Out of scope
Drafts & sent view, notification settings (branch `drafts-notify`).

## Defaults and rulings
- Preflight: A1, A2, A4, B3 are real from the code. B6 looks like the scene, not the app.
- A1: one helper on `facts.archived` (not `composer_bar`, which is also empty for an unknown name), at command time and again when an upload posts after its bytes are up. Copy: "This conversation is not available." A failed message stays failed, text goes back to the draft, a recording stays kept. Slash commands and picking files are not covered: the composer is not there and the server answers.
- A2: a create event matches the pending section by name and emoji; a remote delete leaves a tombstone checked before put back.
- A4: step the page back as `channel_files.rs` does, on page 1 refetch and merge.
- B5: icon tile gives way first, then the info line; Download stays.
- B7: reproduce first. The clearance sibling is deliberate (edit boxes grow up); keep that behaviour.
- C8: command.rs is one enum: leave it unless over the limit. app state.rs into workspace.rs, state_launch.rs, row_state.rs; core sync/mod.rs into view_state.rs and core_handle.rs.
