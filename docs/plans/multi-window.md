# A conversation in its own window

Goal: a conversation can be opened in its own window. Work continues over several landings on main, so this file is there too; the last step deletes it.

## Facts (checked on 88567ce6)

- Rune: `Tx::open_shared_window(SharedWindowSpec::new(key, title, size, view))` opens a second native window on the same app state. `view` is a plain `fn(&S, &mut Cx<S>) -> El` and cannot capture: it finds its conversation by `cx.window_key()`, handlers by `tx.window_key()`. The spec has `on_close_request`, `on_close` and `on_focus`, none of which is given the key; whether `tx.window_key()` is set in them is not checked yet. `--snap --window KEY` draws it headless.
- Core: `Model::view` (`model/view.rs`) is the only builder of `ViewState`. The commands without a channel that act on the open conversation: `LoadOlder`, `SetChannelTab`, `LoadMoreChannelFiles`, `RetryChannelFiles`, `CloseThread`, `HighlightSeen`, `RowsShown`. The others carry one, but core applies many only when it is the selected one (`sync/history.rs`, `sync/serve.rs`, `views/build.rs`).
- App: `Pane` (`Channel`, `Thread`) is a slot, not a conversation. `pane_info` turns it into the channel, composer key and rows; `State::pane_channel` wraps it. 96 production reads of `view.selected`: 21 draw a piece of the conversation, 52 are its actions and bookkeeping, 23 are what the main window shows.

## Steps

Each lands on main by itself, green, with main releasable. 1 to 3 change no behaviour.

- [x] 1a. Core: `Model.open: OpenConv` holds the open conversation. Read as `model.open.messages`, so each use says so. `Model: opus`
- [ ] 1b. `ViewState.open: ConvView` holds the published fields of the open conversation. `ViewState` derefs to it, as `State` does to `WsUi`: about 2,000 reads in tests and the app stay as they are.
- [ ] 2. App: `WsUi.open: ConvUi` holds what the UI keeps for the shown conversation and its thread.
- [ ] 3. The drawing functions of header, message list, composer and thread take the conversation; their handlers get its id from what was drawn or from `pane_info`, not from `view.selected`.
- [ ] 4. Core opens and closes extra conversations: loading, live events, read marks, typing, drafts, jumps. `Model: opus`
- [ ] 5. Focus, notifications, Dock count and sounds per window.
- [ ] 6. The window: "Open in new window" in the menus as in Slack, the modifier click if Slack has it, close, title, keyboard, screen reader. README, decisions, this file deleted.

First version: header, messages, composer, thread in place. Search, Preferences and dialogs stay in the main window. Windows are not restored after a restart. Closing the main window leaves the others open; signing out closes them.

## For step 4

- `open_timer`, `dm_pause.generation` and `channel_files.seq` drop late answers and live in `OpenConv`: a second one starts them at 0, so an old answer could match the wrong conversation. Number them on `Model` or key them by conversation.
- `dm_pause.linked` belongs to the connection, not to a conversation.
- `seen` is what the app last reported in sight. It may name another conversation than `selected`.
- All core code works on `model.open`. Swapping an extra `OpenConv` into it (`mem::swap`) while an event or command for that conversation is handled reuses that code as it is. Weigh this before threading a conversation through every function.

## Defaults taken

- `ViewState` derefs to `ConvView`, `Model` does not · alt: write `.open.` at every read · cost: a rename of about 2,000 test lines. In `Model` the plain field is needed anyway, to borrow it beside the rest.
