# A conversation in its own window (piece 20): design note, 2026-12-25

Facts read from main 249f3aca and the pinned Rune.

- Rune can do it: `Tx::open_shared_window(SharedWindowSpec::new(key, title, size, view))` opens a second native window on the
  same app state, with its own focus, keys and close handling. `--snap --window KEY` tests it headless.
- We are not ready: one open channel and one thread per workspace is built in. In slack-core: `Model.selected`, `messages`,
  `older`, `thread`, read marks, `window`, and about 20 fields of `ViewState`. In the app: about 30 single fields of `WsUi`, one window
  handle in ui/window.rs and one in badge.rs, one focus flag. Header, message list and composer read "the selected channel".

| Way | Cost | Locks in |
|---|---|---|
| A. Take the open conversation out of `Model`, `ViewState` and `WsUi` into its own struct, then allow more than one | Large: most files of core sync and app ui, 6 to 8 landings | Nothing bad: cleaner code, about one message list of memory per extra window |
| B. A second core per window with its own connection | Medium | Two connections and syncs per window, double memory, drafts and read marks that race |
| C. A second app process | Small | As B, plus two processes writing one cache. No |

Choice when it is built: A. Order: (1) struct in core with one instance, moves only; (2) the same in the app; (3) header, list and
composer take a conversation argument; (4) core opens and closes extra conversations, read marks, loading and typing per conversation;
(5) focus and notifications per window; (6) the window, "Open in new window" in the menus, Cmd-click. Only 6 is visible.
First version: header, messages, composer, thread in place. Search, Preferences and dialogs stay in the main window. Windows are not
restored after a restart. Closing the main window leaves the others open; signing out closes them.

Default taken: not now. The cost is high and it touches nearly every file, for something used weekly at most. Speed, memory and polish
go first. Casper can move it up.
