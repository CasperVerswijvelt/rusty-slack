# Review later

Defaults taken while Casper was away ("Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."). One line each: phase, choice taken, alternative, cost of changing it later.

## Phase 1 defaults

- Phase 1 · Gateway event shapes come from public docs; `slack-probe` was not run against the live gateway (it reads the Keychain, nobody was there for the prompt) · alt: record real shapes once with a `--gateway` probe mode · cost: a small probe task, then parser fixes if shapes differ.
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
- Phase 1 · "Mark unread" from another client is honoured only when the read event carries an unread count above 0 · alt: always trust an older cursor · cost: small, depends on real event shapes.
- Phase 1 · Emoji picker: search plus a grid of standard emoji, first 288 results, no categories, no names on cells · alt: Slack's full picker with categories and a name preview · cost: a picker task (issue filed).
- Phase 1 · Dev builds compile dependencies at opt-level 3 (fixed the 30 fps scrolling); the first build after a clean is slower · alt: build `scripts/run` in release · cost: one script line.

## Live check (deferred phase-close check)

Try these with your real account, on your Mac:

1. Scroll a long channel and the sidebar with the trackpad: smooth at 120 Hz? (Low Power Mode caps the Mac at 60 Hz.)
2. In a test channel or a DM with yourself: send, Shift+Enter for a new line, Up to edit the last message inline, delete with the confirm.
3. Open a thread from "N replies", reply, reply with "Also send to #channel" ticked, drag the pane edge, close with X and Cmd+.
4. Add and remove reactions by clicking pills, add one through the picker, insert an emoji into the composer.
5. Leave a channel with unreads, come back: the red "New" divider sits above the first unread; Esc marks read; the sidebar badge clears, also on your phone.
6. Scroll to the top of a long channel: older messages load and the view does not jump.
7. Have someone (or your phone) post, edit, react and reply in a thread: it shows live. Turn Wi-Fi off for 10 s: "Connecting to Slack" shows, then clears and missed messages appear.
8. Watch for any message showing twice or a "Not sent" row that Slack did receive.

Follow-up issues: #9, #10, #11, #12, #13
