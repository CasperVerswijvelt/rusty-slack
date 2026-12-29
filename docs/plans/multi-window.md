# A conversation in its own window

Goal: a conversation can be opened in its own window. Work continues over several landings on main, so this file is there too; the last step deletes it.

## Facts (checked on 88567ce6)

- Rune: `Tx::open_shared_window(SharedWindowSpec::new(key, title, size, view))` opens a second native window on the same app state. `view` is a plain `fn(&S, &mut Cx<S>) -> El` and cannot capture: it finds its conversation by `cx.window_key()`, handlers by `tx.window_key()`. The spec has `on_close_request`, `on_close` and `on_focus`, none of which is given the key; whether `tx.window_key()` is set in them is not checked yet. `--snap --window KEY` draws it headless.
- Core: `Model::view` (`model/view.rs`) is the only builder of `ViewState`. The commands without a channel that act on the open conversation: `LoadOlder`, `SetChannelTab`, `LoadMoreChannelFiles`, `RetryChannelFiles`, `CloseThread`, `HighlightSeen`, `RowsShown`. The others carry one, but core applies many only when it is the selected one (`sync/history.rs`, `sync/serve.rs`, `views/build.rs`).
- App: `Pane` (`Channel`, `Thread`) is a slot, not a conversation. Since step 3 `ui/conv_ui.rs` turns it into its conversation, and `State::pane_info` into the channel, composer key and rows.

## Steps

Each lands on main by itself, green, with main releasable. 1 to 3 change no behaviour.

- [x] 1a. Core: `Model.open: OpenConv` holds the open conversation. Read as `model.open.messages`, so each use says so. `Model: opus`
- [x] 1b. `ViewState.open: ConvView` holds the published fields of the open conversation. `ViewState` derefs to it, as `State` does to `WsUi`: about 2,000 reads in tests and the app stay as they are.
- [x] 2. App: `WsUi.open: ConvUi` holds what the UI keeps for the shown conversation and its thread.
- [x] 3a. Drawing: header, tabs, bookmarks, message list, unread bar, composer and thread take a `Pane` and ask `State::conv(pane)` and `State::conv_ui(pane)` for their conversation, the only place that knows which one it is. Step 6 lets `Pane` name a window; what drawing still assumes about two panes is under "For steps 5 and 6".
- [x] 3b. The handlers and bookkeeping of those pieces do the same, in place of `view.selected` and `open`. What still reads those afterwards means the main window.
- [x] 4a. Core opens, loads, drives, closes and publishes conversations beside the main one: `WindowCommand`, `Core::send_in(&Win, Command)`, `ViewState.extra`. `Model: opus`
- [x] 4b. Message rows and reloads over all open conversations: live events, own posts, catch-up, `Refresh`, DM pause, files by id. `Model: opus`
- [ ] 4c. Read state over all open conversations. `Model: opus`
- [ ] 5. Focus, notifications, Dock count and sounds per window.
- [ ] 6. The window: "Open in new window" in the menus as in Slack, the modifier click if Slack has it, close, title, keyboard, screen reader. README, decisions, this file deleted.

First version: header, messages, composer, thread in place. Search, Preferences and dialogs stay in the main window. Windows are not restored after a restart. Closing the main window leaves the others open; signing out closes them.

## How extra conversations work (4a, 4b)

- `Model.extra` holds one `OpenConv` per channel. `ctx.model` is a `ModelHandle`: locking it for a window swaps that conversation into `model.open` (`Model::enter`), dropping the guard puts it back. `ctx.at(slot)` makes a handler, its answers and its timers work on that window. `ctx.main()` gives the main window's.
- `OpenConv.opening` numbers each opening (0 is the main one, `is_extra()`). A late answer for a closed window, or an earlier opening, gets an empty throwaway.
- Numbers that tell late answers apart come from `Model.seqs` and live in `OpenConv`.
- `windows::acts_in` lists the commands that act in the window they are sent to. All others go to the main window.
- `Model::conversations`, `conversations_mut`, `visited` and `box_shown` look over all windows, from any window's lock. `each_conversation` and `each_extra` put each conversation in `model.open` in turn: only from the main window's lock, and the others cannot be seen meanwhile. Publishing builds from the unswapped state.
- `find`, `copies`, `update`, `redraw`, `add_new`, `remove` and `restore` cover every window, `find` with its own window first. `Removed` remembers which windows had the message.
- One history request serves every window that shows the channel (`Ctx::showing`, `Landing` in `sync/history.rs`): one cache write, then a merge per window. It drops the older request of each of them, so a stale page never lands after a newer one. A thread's answer lands in each window that shows the thread.
- An extra one goes when you close or leave the channel, on `Left`, archive, delete, or a sync that lost its channel. A DM closed on another device stays, as in the main window.

## For step 4c

- Read state looks at the main window only: `at_latest`, `latest`, `notification` (what is open and seen), `marked`, `apply_counts`, `read_elsewhere`, mark unread, mark all read, `drop_mark`, and `ConversationSeen` (`take_back::before` ends every take back on `None`).
- `restart_unread` runs for the main window only: a live message starts no unread bar or "New" line in an extra one. Its gap and catch-up do run there, as `caught_up` needs them.
- A page that any window asks for also merges into the others on its channel, so it can start their waiting open mark (`open_mark_page`). That mark belongs to the window that was opened, and only runs while that one is seen.
- A message for a conversation the sidebar lacks joins no rows, in the main window too: a DM closed elsewhere that stays open shows it after the next load.
- App: taking a view holds the list for a saved line, a "Pinned" line and the bookmarks bar (`intake.rs`, `saved_toggle.rs`) from `view` and `open`, the main window's only. An extra window needs its own.

## For steps 5 and 6

- What still reads `view.selected` or `open` directly means the main window: new views landing, the channel's file list, the thread pane's layout and width, sidebar, search, navigation, views, workspaces and dialogs.
- Some reads of the list and composer still follow the main window: `ease_folds`, `ease_texts`, `restore_focus` (it sets `edit_reveal`), `file_delete.rs`, `change_row_heights`, `upload_pane`, the keys in `keys.rs` that start with no pane (react, leave the thread), restored failed edits, the day jump's scroll and calendar state.
- Two panes in one window are assumed by: `Pane::Channel` literals and matches, the pane-indexed arrays (`jump.rs` `slot`, `message_actions.rs` room), element and list keys, `fit` keys (`composer_room.rs`), and the `WsUi` fields both windows would share: `viewer_pane`, `viewer_thread`, `profile_closing`, `folding`, `hovered_picture`, `reaction_tip`, `editing`, `picker`, `menu`, `list_count`.
- `pane_widths.rs` saves only the main thread pane's width.
- View switches must keep meaning the main window: `views/` clears `open.msg_focus` and `open.reported`, search and `workspaces.rs` clear `open.msg_focus`.
- The bookmark bar's drag knows only the main window (`ListDrag` takes plain `fn`s).
- The bookmark removal dialog keeps its state in the main `open`. `plus_target` (core) still reads the main conversation.
- `WsUi.table_presses` and `wide_tables` are per conversation: move them with it. Two windows of different widths must not share `wide_tables`.
- The quit question (`quit_confirm.rs`) is drawn and opened in the main window. It must work when only an extra window is open, and closing the main window then must not quit past it.
- The clip player (branch `clip-player`) is one per app, not one per window.

## Defaults taken

- `ViewState` derefs to `ConvView`, `Model` does not · alt: write `.open.` at every read · cost: a rename of about 2,000 test lines. In `Model` the plain field is needed anyway, to borrow it beside the rest.
- The conversation argument is the `Pane`, not a reference to the conversation · alt: pass `&ConvView` and `&ConvUi` · why: rows and handlers have the pane already, and a handler cannot hold a reference.
- Opening an unknown channel shows the toast a bad link shows and opens nothing. A cache that cannot be read closes the window again · alt: an error in the window.
- A command to a closed window still runs, so a message is not lost, and changes nothing shown.
- App controls, slash commands, recordings and files with a message run for the main window until step 6 needs them · cost: answers such as an ephemeral show there.
- A jump from a window's "Files and links" tab to another conversation shows in the main window · alt: nothing.
