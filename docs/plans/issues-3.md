# Issue batch 3 (removed before landing)

One worktree, one task at a time, in this order. Rulings under each task are settled.

- [x] A. #132: the sidecar remembers a started send. Flag with a serde default (old sidecars load as not started), on disk
  before the send leaves. A sure failure clears a mark its own attempt made, an unclear one keeps it. After a restart the card says
  "This may have been sent already. Check the conversation before you send it again."; the launch message for a single recording says it too.
- [x] B. Right-click selects the word only on macOS (decided in one testable place). Elsewhere: no selection, the menu opens
  as before. Plus Shift+Enter while the formatting strip folds: fix only when about 30 production lines or fewer, otherwise leave.
- [x] C. Model: opus. Missed messages after a reconnect with the window focused: bar and New line start at the first of them when it is
  not on screen once the rows are in. All on screen: nothing changes. A read mark that lands first must not hide them.
- [x] D. An open edit survives leaving: kept in memory per message (channel, thread pane too), the text and selection of the
  edit come back with the row, nothing is sent. Lost only by Save, Cancel, deletion of the message, or quitting.
- [x] E. Join bar in place of the box for a channel not joined (also a thread's box there). Archived channels stay as they are.
  Swap follows docs/motion.md. A draft for that channel is kept.
- [x] F. #130: microphone in the pencil's place, size and colour, for a conversation; in the Threads list for a thread. Both: microphone.
  A thread's recording does not mark the channel row (as with drafts). Shown until sent or deleted, not while still recording.

## Defaults taken and notes

A (#132):
- The card's note shows on the restored preview only. While sending, and after a failure, the status or error line stands alone.
- An attempt clears the mark only if it was not set when the attempt began, or if it looked the message up and found it
  absent for a mark this run made. A mark left by an earlier run stays until the recording is sent or deleted: no failure
  here says anything about that send.
- A send ended by sign-out or by discarding the message box keeps the mark.
- A reply also sent to the channel is marked before the completing call that precedes the share.
- No demo snap: the demo's recordings folder is new on each run.

B:
- Off macOS a right-click leaves any selection as it is. "Copy" shows only for a selection in the clicked message, as before.
- Shift+Enter during the strip fold: left. It reproduces headless (the box top moves about 19 px in one frame), but Rune lands
  changed frames on fold ticks and no small app-side fix keeps the other motion (`docs/motion.md` already says it lands at once).

C:
- Core asks for the rows on screen after a catch-up (`ViewState::rows_asked`), the app answers once their frame is out
  (`Command::RowsShown`), and core decides. A partly visible first message counts as on screen, as for the bar.
- Until the answer, no message gets a "New" line, also a live one that lands before the catch-up page.
- Losing the focus or a jump to a date before the answer: not seen, bar and line start. Another conversation: its own cursor rules.
- A list hidden by a view, the search results or a covering thread: not on screen.
- An automatic read mark since the link went down does not count as having read what was missed. A read on another device does.
- A conversation opened while the link is down keeps its line at the read cursor, on screen or not.
- An older "New" line in view goes as the line starts again, so the rows below it move up by its height, as when unfocused.
- Join messages count, as they do in the bar today.

D:
- Only changed text is kept. An unchanged box is dropped when you leave it. A box on refused or unconfirmed text counts as changed.
- There is still one edit box. A box replaced by starting another edit (either pane) returns only when its edit is started again.
  One left by navigating returns with its row, unless another box is open then: it waits for the next time or its edit.
- A session that expires on its own keeps the boxes; signing out removes them with the workspace.
- A message deleted while its box is away is never shown again; the unused text stays in memory until quit.

E:
- The bar is one centred card in the box's place: "You are viewing #name" (a lock instead of # for a private channel), then the button.
- Membership comes from `conversations.info`, asked for a link's channel and a jump's. A thread opened from a view in a channel not visited keeps its box (unknown).
- A channel only visited has its box until Slack answers, and for good if that call fails.
- The bar's join (`Command::JoinShown`) opens nothing; the channel browser's `Join` is as before.
- The box also takes the focus when you join in another client and nothing had it.
- Demo: a channel not joined gets four invented messages at its first visit; `RUSTY_SLACK_DEMO_OPEN` opens it.

F:
- Unsent from the stop until sent or deleted: also while the file is written, while sending and after a failure.
- The sidebar's filters and collapsed sections ignore drafts, so they ignore a recording too.
- In the Threads list the microphone sits after the unread count, in the secondary text colour, labelled "Unsent recording".
- A signed-out workspace keeps the mark: the recording is still there.
- No demo hook: the snaps were taken by a temporary test.
