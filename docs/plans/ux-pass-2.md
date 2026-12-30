# UX pass 2

Goal: the most used flows feel right and never show wrong or stale content, in Slack's own look. No redesign, no new features.
Out: a real account, a Rune bump, accessibility of menus, lists, focus and Threads cards (`a11y-second`), extra windows, read marks, history pages and scroll cost (`window-polish`).

## Part A, known problems
- [x] A1 After a reconnect the threads listed in the open Threads view are refetched, few requests, rate limits kept. Test: a reply sent during the gap shows; nothing is asked while the view is closed.
- [x] A2 Drafts keep underline if the stored form can hold it without dropping old drafts; else the cost goes in docs/review-later.md. Test: underline round trip, an old draft reads the same.
- [x] A3 Icons-only rail: the badges on Activity and Later. Decide scene or bug; fix a bug.

## Part B, flows
- [x] B1 Walk flows a to j headless, list findings with proof.
- [ ] B2 Fix the most met ones, up to about 15 (tasks below).

## Tasks for B2
- [x] T1 core: a conversation whose history is still loading shows placeholders, never "No messages yet"; the same for the other lists. Test: held history, then the answer; a failed answer ends the wait.
- [x] T2 core: a failed message never puts an older day divider under a newer one. Test: failed yesterday, newer message today.
- [x] T3 core: Enter while a file is uploading says what happens to the text. Check first.
- [x] T4 app: an older page lands without the 58 pt jump. Test: the row in view holds its place in every frame.
- [x] T5 app: "Sending..." does not cover the last line.
- [x] T6 app: Back to search results (and other views where the same mechanism does it) keeps the place; a fresh open starts at the top. Test on search results.
- [x] T7 walk again: picture viewer, thread in a narrow window, side lists, 200%, light, toolbar at the right edge.
- Review round 1: C, 3 majors (Threads row stays bold after a gap reply is read; dated time in Compact; placeholders after a quiet rate limit), 4 minors.
- F1 (branch ux-pass-2): the review findings.
- F2 (branch ux-pass-2-b): the message list jumps 53 px just after start; focus lost after removing a pasted tile; a click in the middle of a short Later row completes it.

## Rulings and defaults
- A3 was the scene, not a bug.
- Search results and "views keep no scroll position": the goal asks to keep the place, so Back restores it; note in review-later.md.
- No "jump to latest" control: a new feature, goes in the report.
- Toolbar over the top row in a wide pane: recorded choice with a cost, left.
- T3 was already clear: while a Send waits, Send is disabled and Enter leaves the text in the box. Pinned by a test, no code change.
- Send order: posts to a channel already wait for each other.
