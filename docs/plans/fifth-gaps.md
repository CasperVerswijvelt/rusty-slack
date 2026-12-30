# Fifth gaps

Goal: the remaining gaps with Slack that need no real account. The last commit deletes this file.
Out: huddles, canvases, lists, Slack AI, workflow builder, auto-update, slack:// links, linked video players, people outside the workspace, anything that needs a probe. Not ours: items of `a11y-second` and `ux-pass-2`.

## Tasks
- [x] 1 `markdown` blocks: all documented syntax drawn with the existing message pieces, unknown syntax as text, never an empty row. Parser in slack-core. Tests: one per construct that can go wrong (nesting, tables, code with markers inside, unclosed markers, links), an unknown construct keeps its text, a block alone in a message gives a row. Demo message.
- [ ] 2 Clean up channels: what Slack offers per its help pages, from read marks we have. Picks, a confirm, then leave or mute, with the private channel warning. Tests: which channels are listed (never one whose last view is unknown without saying so), nothing sent before the confirm, a failed leave keeps the channel and says so.
- [x] 3 Fifth comparison (scout). Built from it:
- [x] 4a Find inside one sidebar section, its filtered-out conversations included
- [x] 4b Optional reminder to add alt text before pictures are sent
- [x] 4c Files opens with what you looked at recently (this computer only)
- [x] 4d Unread messages limited to chosen sidebar sections
- [x] 4e Add people: paste many names or emails, or pick a user group
- [x] 4f Edit your own snippet: opens Slack in the browser
- [x] 4g A key that reads the unread summary to a screen reader
- [x] 4h A thread in a window of its own

## Rulings and defaults
- Clean up: the read mark is the newest message read, not the moment of viewing. The dialog says so, adds visits kept on this computer, and shows channels without a mark as unknown. Nothing is picked in advance.
- Bulk archive (Slack offers it in the same place) is left out: it hits every member. Goes in the rest list.
