# keys-commands (roadmap piece 23)

Branch `keys-commands` from main 5e73fc79. Deleted before landing. One commit per task, tests first.

Slack's lists as plain text (scratchpad): `keys-commands-help-202395258.txt` (unsend), `-201374536.txt` (shortcuts), `-201259356.txt` (commands).

## Tasks
- [x] 1A Text loss, each reproduced in a test first:
  a) text typed on while a recording is sending survives a quit; b) text in a New message box whose conversation is still opening survives a quit; c) a GIF chosen in a box survives a restart.
- [x] 1B d) a search hit in a public channel not joined shows the Join bar from the first frame, never the box; e) closing a DM while Back still loads a preview keeps every history entry but the closed one.
- [x] 2 Take back a message (Model: opus, can lose text or delete a wrong message).
- [x] 3 Shortcuts.
- [ ] 4 Slash commands. 4A done (the table and the commands that only open something).
- [ ] Close: docs, snaps, review, land, plan deleted.

## 2: take back
- Core decides: a pure rule plus a command (`slack-core`, new module), the clock injected so tests need no waiting. Candidate = the last message *this app* sent from this composer (channel or thread), under 15 s ago counted from Send (accepted late still counts from Send), conversation not left since.
- App only asks when the box is empty (text, files, GIF, recording) and the box's own undo stack is empty. Undo in the box always wins.
- After a send the box's undo stack must not bring the sent text back while the message stays (check what Rune does at a programmatic clear).
- Still sending: drop it from the queue if the call has not started; otherwise delete once Slack has answered. Failed ("Not sent") rows are not a candidate. A second press while one is pending does nothing. The text goes back at once only if the message is certain to go; otherwise when the delete succeeds. If the user typed meanwhile, never overwrite: put the text back the way a failed send gives text back.
- Scheduled messages, slash commands, edits, forwards: not a candidate. "Also send to channel": the existing delete's behaviour; if it leaves the other copy, not offered.
- Failed delete: message stays, box stays empty, the existing delete error line shows.
- Files: only if the existing delete handles them and they can return to the box; else not offered.
- Success is announced politely ("Message taken back"). The deleted row uses the existing delete's motion.
- Mentions, links, emoji and formatting return as they were sent.
- No confirmation (Slack asks once, with "Don't show me this again"): the text is back in the box, so nothing is lost. Logged in review-later. No preference: Slack has only that checkbox.
- Shown in the shortcut list. Write switched off on a real account: same rule as the existing delete.

## 3: shortcuts
Table first; the list, the resolver and tests follow it. Digits by physical key. Add when it has a target:
- Cmd/Ctrl+Shift+J: the downloads (whatever target exists: files view or downloads folder; preflight decides).
- F1: help. Target if any (Help menu item), else the shortcut list.
- Ctrl+T on Windows and Linux: jump, beside Ctrl+K.
- Message list with a message focused: Home/End first and last loaded message, Page Up/Down one page, Shift+Page Up/Down previous and next day. In a box these keys stay with the text.
- Left on a focused thread message leaves the thread: focus to the root in the channel. If Slack's docs say otherwise, follow them.
- X in Activity only if a clear or dismiss action exists.
- Cmd+W, full screen (Ctrl+Cmd+F, F11): check what macOS menu and Rune do. Add only what is missing; Cmd+W must never quit on macOS or lose a draft.
- Windows and Linux: Ctrl+Shift+digit as well as Alt+digit for rail tabs. While a box has focus, the chords of the box (Ctrl+Shift+7, 8, 9 now) win. Resolve by physical key: Ctrl+physical digit is a workspace (0 zoom), Ctrl+Shift+physical digit a tab (0 More), on every layout. A key with no known place keeps today's meaning (AZERTY types a digit with Shift). Pin both.

## 4: slash commands
A core table: name, aliases, hint, description, action. Each maps to an existing action (none guessed); names not in the table still go to Slack. `/help` list from article 201259356: also /collapse /expand /leave /mute /topic /invite /gif /send /dm /downloads /mentions /saved /status /dnd /shrug where not yet done.
- `/archive`, `/remove`, `/kick`: the menu's own confirmation. Both go through the shared archived check and the same permission rules as the menu.
- `/dm` without a person opens the DMs view (Slack's list); `/dm @someone text` acts as `/msg` (the brief). `/msg` to a person or channel sends the text through the normal send path (drafts, failed row, @channel warnings) and opens that conversation; with no text it only opens it.
- `/feedback`: our GitHub issues page.
- A command that opens a view leaves an unrelated draft alone. A command that cannot run (bad argument, archived, switched off) gives the text back and says why, in the existing ephemeral row.
- A workspace command with the same name as one of ours: ours wins, as in Slack.
- Suggestions show ours with a short description, no duplicates with Slack's own `commands.list` rows.

## Defaults
(add here, then to docs/review-later.md)
- A restored New message pane is forgotten once it has neither text nor people.
- Join bar: a public channel missing from the joined list counts as unjoined until Slack says member, also when its answer leaves membership out. A jump with no name for the channel keeps the box.
- Take back: see "Composer" in docs/review-later.md.
- Shortcuts: see "Shortcuts" in docs/review-later.md.

Rulings after preflight (facts with file:line are in the task prompts):
1. 1b: people and text go to a store pref when Send is pressed and leave it when the conversation has opened (then it is that DM's draft or outbox) or failed back into the pane. At the next start the New message pane opens with both; nothing is sent by itself. An existing draft of that DM is never overwritten.
2. 1c: GIFs kept in a pref per composer key (only what redraws the tile), also for the pane if cheap.
3. 1d: bar while membership is unknown for a visited public channel not in the joined list; the list not loaded yet is not "not joined".
4. 1e: settle the pending step first; the same for a DM closed elsewhere and a channel left.
5. Take back: only text sends accepted with a known ts or not yet posted. GIF, file and recording sends: not offered (delete leaves the file). Opening another conversation or view ends it. A failure uses the existing `ctx.fail` banner. No write-off constant exists for delete, so none added.
6. The composer's key preview handles Cmd+Z, since a focused input eats it. Check the macOS Edit menu's Undo too.
7. Downloads: opens the downloads folder in the system's file manager (`/downloads` too); Slack has a list, we have none.
8. F1: the shortcut list. X in Activity: beside C (clear). Cmd+W: the window menu has it already, signed out still quits; Ctrl+W added on Windows and Linux with the close button's behaviour. Full screen: Ctrl+Cmd+F and F11 (not on macOS).
9. `/status` stays ours (opens the status dialog, or sets it). `/leave` keeps its behaviour (no confirmation today).
10. `/msg` or `/dm` to someone unknown or a channel not joined: text given back with the reason. `/msg` with @channel uses the target's own warning. The target's draft is left alone.
11. `/archive`, `/remove` with facts not loaded: load first, then confirm; no right: say so.
12. /create workflow, /workflow, /huddle: no target, still sent to Slack as today. /remind too.
