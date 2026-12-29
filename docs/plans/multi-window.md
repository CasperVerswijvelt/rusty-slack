# A conversation in its own window

Goal: a conversation can be opened in its own window. Work continues over several landings on main, so this file is there too; the last step deletes it.

## Facts (checked on 88567ce6)

- Rune: `Tx::open_shared_window(SharedWindowSpec::new(key, title, size, view))` opens a second native window on the same app state. `view` is a plain `fn(&S, &mut Cx<S>) -> El` and cannot capture: it finds its conversation by `cx.window_key()`, handlers by `tx.window_key()`. The spec has `on_close_request`, `on_close` and `on_focus`, none of which is given the key; `tx.window_key()` is set in them. `--snap --window KEY` draws it headless.
- Core: `Model::view` (`model/view.rs`) is the only builder of `ViewState`. The commands without a channel that act on the open conversation: `LoadOlder`, `SetChannelTab`, `LoadMoreChannelFiles`, `RetryChannelFiles`, `CloseThread`, `HighlightSeen`, `RowsShown`. The others carry one, but core applies many only when it is the selected one (`sync/history.rs`, `sync/serve.rs`, `views/build.rs`).
- App: `Pane` is a window and a slot (channel or thread), not a conversation. `ui/conv_ui.rs` turns it into its conversation, and `State::pane_info` into the channel, composer key and rows.

## Steps

Each lands on main by itself, green, with main releasable. 1 to 3 change no behaviour.

- [x] 1a. Core: `Model.open: OpenConv` holds the open conversation. Read as `model.open.messages`, so each use says so. `Model: opus`
- [x] 1b. `ViewState.open: ConvView` holds the published fields of the open conversation. `ViewState` derefs to it, as `State` does to `WsUi`: about 2,000 reads in tests and the app stay as they are.
- [x] 2. App: `WsUi.open: ConvUi` holds what the UI keeps for the shown conversation and its thread.
- [x] 3a. Drawing: header, tabs, bookmarks, message list, unread bar, composer and thread take a `Pane` and ask `State::conv(pane)` and `State::conv_ui(pane)` for their conversation, the only place that knows which one it is. Step 6 lets `Pane` name a window; what drawing still assumes about two panes is under "For steps 5 and 6".
- [x] 3b. The handlers and bookkeeping of those pieces do the same, in place of `view.selected` and `open`. What still reads those afterwards means the main window.
- [x] 4a. Core opens, loads, drives, closes and publishes conversations beside the main one: `WindowCommand`, `Core::send_in(&Win, Command)`, `ViewState.extra`. `Model: opus`
- [x] 4b. Message rows and reloads over all open conversations: live events, own posts, catch-up, `Refresh`, DM pause, files by id. `Model: opus`
- [x] 4c. Read state, notifications and sounds over all open conversations: only the window in front reads. `Model: opus`
- [x] 6a. App: every piece of a conversation works for a conversation in a window of its own, with state per window. No window opens yet. `Model: opus`
- [x] 6b. The window: "Open in new window" in the menus, Cmd or Ctrl click on a conversation name, both as in Slack. Close, title, keys, focus, and what it tells core (list under "What the app must send"). `Model: opus` (focus and read reports across windows)
- [x] 6c. Clips, dialogs, the quit question, closing, signing out, toasts, ticks, small widths. `Model: opus` (quitting and closing can lose typed text)
- [ ] 6d. README, `docs/accessibility.md`, decisions, the shortcut list, measurements, this file deleted.

First version: header, messages, composer, thread in place. Search, Preferences and dialogs stay in the main window. Windows are not restored after a restart. Closing the main window leaves the others open; signing out closes them.

## How extra conversations work (4a, 4b)

- `Model.extra` holds one `OpenConv` per channel. `ctx.model` is a `ModelHandle`: locking it for a window swaps that conversation into `model.open` (`Model::enter`), dropping the guard puts it back. `ctx.at(slot)` makes a handler, its answers and its timers work on that window. `ctx.main()` gives the main window's.
- `OpenConv.opening` numbers each opening (0 is the main one, `is_extra()`). A late answer for a closed window, or an earlier opening, gets an empty throwaway.
- Numbers that tell late answers apart come from `Model.seqs` and live in `OpenConv`.
- `windows::acts_in` lists the commands that act in the window they are sent to. All others go to the main window.
- `Model::conversations`, `conversations_mut`, `visited` and `box_shown` look over all windows, from any window's lock. `each_conversation` and `each_extra` put each conversation in `model.open` in turn: only from the main window's lock, and the others cannot be seen meanwhile. Publishing builds from the unswapped state.
- `find`, `copies`, `update`, `redraw`, `add_new`, `remove` and `restore` cover every window, `find` with its own window first. `Removed` remembers which windows had the message.
- One history request serves every window that shows the channel (`Ctx::showing`, `Landing` in `sync/history.rs`): one cache write, then a merge per window. It drops the older request of each of them, so a stale page never lands after a newer one. A thread's answer lands in the cache and in each window that shows the thread, unless the answer to a newer request is in already (`Model::may_land`).
- A pass over the open conversations (catch-up, `Refresh`) remembers that one of them failed (`Pass`): a later page does not end `Offline` or the error. The catch-up runs again only when Slack was not reached.
- An extra one goes when you close or leave the channel, on `Left`, archive, delete, or a sync that lost its channel. A DM closed on another device stays, as in the main window.

## How reading works (4c)

- `Model.front` is the window in front: `Command::WindowFocus(Option<Win>)`, the main one until the app says otherwise. It is cleared when that window's conversation closes.
- `in_front(conv)`, `in_sight(channel)` (this window, in front, its messages shown) and `front_conv()` are the only questions about it. Both mark timers, `ViewedLatest`, `at_latest`, `ThreadSeen`, the announcement and the notification ask them.
- A window that leaves the front, or closes there, sends the mark of what the sidebar already shows read at once (`read_unmarked`) and drops its other waiting marks. An open mark starts its whole second again when the window is back; the other mark waits for a new `ViewedLatest`.
- One read position per channel. The divider, the bar and the missed messages are per window. `Model::mark` ends the bars it covers in the other windows, `read_elsewhere` in all, `MarkRead` and mark all read in all. The "New" line stays, as after a read on another device. `mark_unread` moves the line in all, and its hold is per channel.
- A message seen in front as it comes starts no bar and no "New" line in a covered window on that channel. Any other starts one in every covered window.
- A page fetched for one window can still ready the open mark of another: its second runs only in front.
- `None` seen ends only the take backs whose message box no other window shows.
- The Dock count comes from the sidebar's rows, so it needs nothing.

## How the app keeps windows apart (6a)

- `State` derefs to `WsUi` (a workspace), `WsUi` to `WinUi` (the window in turn). Everything one window has open, folded, hovered or typed in is in `WinUi`. The other windows wait in `WsUi.others`. What stays in `WsUi` is shared: composers, folds, media, status and "taken back" bookkeeping.
- Rune calls `enter_window` and `leave_window` (`turn_scope_with_key`, set in `main.rs`) around every turn of a window. They swap its `WinUi`, its view and its native measures (`Frame`: size, focus, scale) into place. So a view fn, a handler or a poll reads `self.view`, `self.menu` or `self.editing` and gets its own window's. At rest the main one is in place.
- An extra window's `WinUi` starts when its conversation appears in `view.extra` and goes with it (`windows_taken`). Its open edit is parked, and is back when the message shows again.
- `s.pane(slot)` is the pane of the window in turn. `Pane::CHANNEL` and `Pane::THREAD` are the main window's. A pane says its window only for what outlives a turn: the clip that plays, a recording, a saved edit.
- The main window's intake (`refresh`) hands each extra window its view. The window takes it at its next poll (`poll_window`), with its own holds, folds and scroll keeping.
- Popups of the app itself (Preferences, switcher, sign in) are on `State` and belong to the main window.

## What the app must send

To the core of the workspace the window belongs to:

- `WindowFocus(Some(Win::Conv(channel)))` when such a window comes to the front, `Some(Win::Main)` to the active workspace for the main one, `None` to every other core, and to all when the app loses the focus. Always before the reports below: core ignores `ViewedLatest` and `ThreadSeen` from a window that is not in front.
- Per window, on a change: `ConversationSeen` (`None` when covered or not in front), `ViewedLatest` or `ScrolledAway`, `UnreadSeen`, `Notices(ThreadSeen)`, and `RowsShown` for its `rows_asked`. A command sent in a window's turn goes to that window. Back in front it must report `ViewedLatest` again, as the main window does.

## The native windows (6b)

- `conv_window.rs` has them. "Open in new window" sends `WindowCommand::Open`. Core publishes the conversation in `view.extra`, `windows_taken` makes its `WinUi`, and `open_windows` in the main window's poll opens a native window for each `WinUi` without one. A `WinUi` that goes closes its window (`Native::drop`). A window that closes sends `WindowCommand::Close`.
- `poll` is the main window's. `poll_window` is the part any window runs in its own turn: title, minimum size, clip, recording, PDF, slash commands.
- `State.front` is the window in front, `None` when another app is. `window_focus` runs in the turn of the window that gained or lost it, and tells core before it reports what is read. Another window may hear of its loss later than the new one of its gain, so the gain reports for both.
- `hand_to_main` runs something in the main window with the workspace of the window in turn, and brings it forward or opens it. It closes Preferences there first, which would hide or refuse it. `raise_main` does it in the workspace the main window shows. A function that shows something only the main window has calls it first thing when `!in_main()`. `Win::shows_in_main` (core) says which commands do.
- A recording and a clip have an owner window: only its turn polls them. A recording whose window closes ends as when its channel is left, and the main window owns it from then on.
- A slash command says which window it was sent from (`SlashOpened.window`, `GifOpen.window`), and that one carries out what it opens, wherever the focus went. `/msg` shows its conversation in the main window: core says so (`SlashOpen::MainWindow`) and it comes forward.
- Core answers a `Close` later. A conversation opened again meanwhile waits for that answer (`Native::again`), which would close the new window.
- Rune draws no covered or minimised window, and its poll does not run. What wakes the app wakes every visible window. A poll that moved only what its own window draws (a frame of a clip, the time of a recording) says so (`redraws`, `Tx::local_only`), and no other window redraws.

## Closing, quitting, dialogs (6c)

- `State::another_open` is the question every close asks: with another window open, closing one quits nothing. After the last one `slack_core::close_action` decides, whichever window that is. When the last one goes by itself (its channel was left, the session ended) nothing asks: `keep_a_window` brings the main one back where no Dock or tray can.
- Only the main window's own turn and `open_main` say that it is open again (`window_reopened`).
- A held quit asks in the main window (`hold_quit` runs in its turn), which comes back or forward for it.
- `open_windows` runs at a wake too, so a conversation opens in a window while the main one is closed.
- `windows_taken` closes the windows of a signed out workspace, and tells core to let go, so they stay closed after signing in again.
- What is filled in for a snippet moves to the main window's state when its window goes, and to whichever window opens the dialog for that box next. A send is numbered (`SnippetSend.from`) and only the draft it was made of takes its end. That draft joins no other one before it failed. The composer and an open edit are kept as before. Any other form ends as with Cancel.
- Core keeps one large text and one PDF per workspace: opening a second closes the viewer of that kind in the other window. The answer to "Invite" is in `ConvView`, one per window.
- An app's dialog and the status form are the main window's: it comes forward with them.
- A toast and what a screen reader hears go to one window (`news_window`): the one in front, else the main one, else any open one. `WsUi.toast_in` keeps a toast where it began.
- A clip belongs to the window it was started in, and so does its bar (`Frame.bar`): it plays on there when its message or thread goes out of sight. Closing the window stops it.

## For 6d

- A message for a conversation the sidebar lacks joins no rows, in the main window too: a DM closed elsewhere that stays open shows it after the next load.
- `change_row_heights` and `set_show_media` ease only the window in turn: the list of another may move when scrolled up.
- On Linux, bringing an extra window forward from a notification has no activation token: the desktop may only mark it.
- The thread's width is one for all windows, saved from whichever changed it.
- README, `docs/accessibility.md`, decisions, the shortcut list (Cmd or Ctrl click), measurements with one, two and four windows.

## Defaults taken

- The window in turn is swapped into place, as `Model::enter` does in core · alt: look a window up by its pane at each read · cost: a rename of every read, and a wrong one reads the main window silently.
- `ViewState` derefs to `ConvView`, `Model` does not · alt: write `.open.` at every read · cost: a rename of about 2,000 test lines. In `Model` the plain field is needed anyway, to borrow it beside the rest.
- The conversation argument is the `Pane`, not a reference to the conversation · alt: pass `&ConvView` and `&ConvUi` · why: rows and handlers have the pane already, and a handler cannot hold a reference.
- Opening an unknown channel shows the toast a bad link shows and opens nothing. A cache that cannot be read closes the window again · alt: an error in the window.
- A command to a closed window still runs, so a message is not lost, and changes nothing shown.
- App controls, recordings and files with a message run in core for the main window. An ephemeral shows in every window with its conversation.
- A notification stays away when the window in front shows the conversation, also scrolled up, as the main window did before · alt: only at its latest rows.
- The person of a DM the sidebar lacks is in `presence_sub` while any window shows it, the main one too, also with no other window open. Before, their dot there was never updated · alt: extra windows only.
- Coming back to a window does not end a mark unread, only opening the channel again does, in any window · alt: focus ends it.
- A jump from a window's "Files and links" tab to another conversation shows in the main window · alt: nothing.
- "Open in new window" stands first in the row's menu. The header's menu has it too, but not in the window itself. The conversations of the sidebar and of the DMs tab take Cmd or Ctrl click. There a DM the sidebar lacks has only this item in its menu · alt: also a channel mention, as a link in a browser.
- Cmd or Ctrl click with the window already open brings it forward · alt: a second one.
- The window opens 32 points right and down of the main one, one step more for each open already, 800 by 720 points. Its place and size are not remembered · alt: per conversation.
- A profile card, a group, the details and the search from an extra window show in the main one, which comes forward · alt: draw them in place, later.
- A link to the same conversation without a message does nothing there.
- The sound for a notification also plays with the app in front, as before. The Dock or taskbar flashes only when no window of the app is in front.
- What a window hands to the main one closes Preferences there, which keep what was set. Another dialog there may hold typed text: it stays, and what was handed does not open over it · alt: close that too.
- The quit question is always in the main window, also when only others are open · alt: in the window in front.
- The window in front when a toast comes is taken for the one that caused it · alt: carry the window through every command.
- While a snippet is being sent, the dialog for the same box in another window can be written on but not sent, and says why · alt: send several at once in core.
- Closing a window with a form, a forward note or a schedule open drops what is in it, as Cancel does. A snippet's text is kept · alt: ask first.
- A second large text or PDF closes the first one's viewer in the other window · alt: one per window in core.
