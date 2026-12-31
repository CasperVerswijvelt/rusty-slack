# Conversation windows

A conversation can open in a native window of its own, with its header, messages, composer and thread. Everything else is the main window's.

Cmd+Shift+W (Ctrl+Shift+W on Windows and Linux) reopens the conversation window closed last, in the workspace of the window it is pressed in (`ViewState::reopen_window`). macOS also has it in the Window menu.

## A thread's window

"Open thread in new window" (the button in the thread pane's header, or a message's More menu) opens a window the thread fills: its header, replies and reply box, titled "Thread in #channel". Asking again brings it forward.

- Its key in `Model.extra` is the channel and the root ts (`thread_window_key`, `window_parts`). It is a conversation window of that channel whose thread pane covers the messages, so drafts, reopen, sign-out and leaving the channel work as for any window.
- The channel is never drawn there (`Model::shown_in`), so the window marks nothing in it read. A link or command for anything but this thread goes to the main window. "Copy link" on its first message names the thread there, so that link stays.
- The thread cannot be closed, only the window.

## Core

- `Model.open: OpenConv` is the conversation in turn, `Model.extra` holds one per other window, keyed by channel, and by root for a thread alone. Locking `ctx.model` for a window swaps its conversation into `model.open` (`Model::enter`), and dropping the guard puts it back. `ctx.at(slot)` makes a handler, its answers and its timers work on that window.
- `OpenConv.opening` numbers each opening (0 is the main one), so a late answer for a closed window gets an empty throwaway.
- `each_conversation` and `each_extra` put each conversation in `model.open` in turn: only from the main window's lock, and the others cannot be seen meanwhile.
- `windows::acts_in` lists the commands that act in the window they are sent to (`Core::send_in`). All others go to the main window.
- One history request serves every window that shows the channel: one cache write, a merge per window.
- A history or thread answer is dropped only once a newer one is in (`may_land`), so a newer request that fails drops nothing.
- `ViewState` derefs to the main `ConvView`, `ViewState.extra` holds the others.

## Front and reading

- `Model.front` is the window in front (`Command::WindowFocus`). Only `in_front`, `in_sight` and `front_conv` ask about it: mark timers, `ViewedLatest`, `ThreadSeen`, announcements and notifications.
- A window that leaves the front sends the mark of what the sidebar already shows read, and drops its other waiting marks.
- What the sidebar showed read when the app reported it in view is owed to Slack: scrolling up or switching in the second after does not drop its mark, and what comes later stays unread. Slack saying anything about the read state meanwhile does drop it.
- One read position per channel. The divider and the unread bar are per window.

## App

- `State` derefs to `WsUi`, `WsUi` to `WinUi`, the window in turn. Rune calls `enter_window` and `leave_window` around every turn, which swap its `WinUi`, view and `Frame` into place. At rest the main one is in place.
- Drawing takes a `Pane` and asks `State::conv(pane)` and `State::conv_ui(pane)`. A pane names its window only for what outlives a turn (playing clip, recording, saved edit).
- A command sent in a window's turn goes to that window. Each window reports `WindowFocus` first, then `ConversationSeen`, `ViewedLatest` or `ScrolledAway`, `UnreadSeen`, `ThreadSeen` and `RowsShown`.
- `conv_window.rs` opens and closes the native windows: core publishes the conversation, `windows_taken` makes the `WinUi`, `open_windows` gives it a window.
- `poll` is the main window's, `poll_window` what any window runs in its own turn.

## What something new decides

- A command: does it act in the window it came from (`acts_in`), or does it show something only the main window has (`Win::shows_in_main`)? A function of the second kind starts with `hand_to_main` when `!in_main()`.
- A state field: per window (`WinUi`), per workspace and shared (`WsUi`), or the app's and the main window's (`State`)?
- A dialog or popup: add it to the extra window's `popups` (`conv_window.rs`), in the main window's order, one line each (a small stack overflows otherwise). Decide what closing that window does with typed text.
- The scrolled up pill is per window and per list (`ConvUi::pills`): what each pane has seen and where its list stands. The read cursor is one per channel, so a window at the bottom clears another's count.
- A toast or a screen reader sentence goes to one window (`news_window`).
- A close asks `another_open` first: with another window open, closing quits nothing.

## Traps

- A read that names no window gets the window in turn. Code running between turns gets the main one.
- Core answers a `Close` later: a conversation opened again meanwhile waits for it.
- Rune draws and polls no covered or minimised window. A poll or handler that moved only what its own window draws says so (`Tx::local_only`), else every other window rebuilds. A key typed in a composer does, unless another window shows that composer (`composer_beside`).
- A core's wake-up redraws the others only when something one of them draws moved (`ViewState::draws_beside_as`, `State::wake_core`): its conversation, its own sidebar row and typing, and every field not named as the main window's. Also a picture that came in, one that ended without or whose failure core forgot, and a sentence to say. A new `ViewState` field redraws until it is named there, and something a window draws from outside the view has to set `beside_moved`. It rebuilds all of them or none.
- A window may hear of losing the front after the next one heard of gaining it, so the gain reports for both.
- A closed window's `Tx` opens nothing: open through `AppHandle`.
- `--snap --window conversation-1` can come out blank (6 of 10 on 2026-12-30): Rune gives an extra window no `settle_ready`, so the shot does not wait for core to open the conversation. Snap again. A window a person opens is made after its conversation and draws it in its first frame (checked headless).

## Limits and defaults

- A message for a conversation the sidebar lacks joins no rows, in either kind of window: it shows after the next load.
- Row height and picture toggles ease only the window in turn: the list of another may move when scrolled up.
- Core keeps one large text and one PDF per workspace, so opening a second closes the other window's viewer.
- The window in front when a toast comes is taken for the one that caused it.
- The thread width is one for all windows.
- App controls, recordings and files with a message run in core for the main window.
- The person of a DM the sidebar lacks is in `presence_sub` while any window shows it.
- A command to a closed window still runs, so a message is not lost.
- On Linux, bringing an extra window forward from a notification has no activation token.
