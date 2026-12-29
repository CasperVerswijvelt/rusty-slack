# Mini player for clips

Goal: a clip you started keeps playing, with its controls in reach, when its message scrolls out of view or something else opens. Voice and video. Deleted before the last landing.

## Behaviour

- One clip under way in the app, as today (`Clips::playing`). It is "away" when its message is not on screen: another conversation, view, search, thread or workspace is open, a covering thread hides the channel, or its row is out of the list's visible rows. A clip in the large view is not away.
- Away and playing or loading: a bar opens. Away while paused inline: no bar, and leaving its conversation frees it as today. Once the bar is open, pausing in it keeps it, until closed.
- The message comes back in view: the bar folds away, the message's own controls take over, nothing pauses.
- Another clip or a recording's preview starts: it replaces this one. Recording pauses it, as today.
- Stops it: its end, Close (position kept while its conversation is open), sign-out or removal of its workspace, its message or file deleted (also in a conversation that is not open), the window closed, quit.
- Failed or too large while away: a toast says so, the bar goes.
- A preview setting or fold that pauses an inline video today keeps doing so.

## The bar

- A full-width row of the window column, under the row of rail and card. It takes layout space, so it covers no message, box or Send button, also in a narrow window, with a covering thread and at 200% zoom. The list stays at its newest message when it was there.
- 44 pt high: for a video a 64 x 36 picture that plays (dropped when narrow), play or pause or the loading ring, sender's name over "position / length", the position slider, speed, sound, "Go to message", Close. Narrow: name elides, slider shrinks, then sound goes.
- Opens and closes with the switcher's fold, `MEDIUM`; at once with Reduce Motion. No element, timer or wake while nothing is away; none while paused.
- A11y: a named group "Clip player"; every control has role, name, state and ring, in Tab order, reached as other regions are. It takes no focus when it opens. Focus in it when it goes: to the message's play button when that is shown, else the message box.
- "Go to message" uses the notification's route (`notice_clicked`), so it also works across workspaces and in threads.

## Tasks

1. [x] Core (`clip.rs`, `media/clips.rs`, `realtime*.rs`, `file_delete`): `ClipLoadState::Gone`: a message or file deleted, or edited to lose the file, in any conversation of that workspace while it is the loaded clip publishes `Gone` and releases the pin. A pure function that tells "deleted" apart from "not shown now". A pure function for what the bar needs of the message (sender's name, title). Tests: delete, file delete, edit, another message's delete leaves it, thread reply; not shown is not gone.
2. [x] App behaviour (`clip_player.rs`, new `clip_player/away.rs`, `intake.rs`, `workspaces.rs`, `new_message.rs`): keep playing when away, `clip_away()`, the message's info kept with the clip, stops as listed. Tests in `tests/media/clips_away.rs`; the five tests that pin a stop on leaving change.
3. [x] The bar (new `ui/mini_player.rs`, `window.rs`, `clips/transport.rs`): drawing, keys, focus, motion, docs, scenes light, dark, narrow, zoom200. Tests: covers nothing, newest message stays, focus, no wakes while idle or paused.

## Defaults taken

- Window closed (Mac): the clip stops, since no window shows its controls.
- "In view" is the message's row, not the clip within a long message.

## Rulings from the plan review (they win over the text above)

1. The bar never drops a video's picture: on the Mac a video no element draws never starts (`rune-media-av` `video/macos/mod.rs:327`). Narrow: the name elides and the slider shrinks first, then the time goes.
2. Core: `MessageDeleted` and `on_changed` return false for an unloaded message (`realtime.rs:328`, `realtime_messages.rs`): check the loaded clip in both and OR it into "changed". A `tombstone` counts as gone without a `files` key. Your own delete goes through `hide` (`sync/writes.rs:331`): cover it. In the app `Gone` is handled before the "no player yet" filter in `clip_view_taken`.
3. The bar's actions act on `Clips::playing`, whatever the active workspace, not on `(pane, source)` through `clip_at`.
4. `large: bool` in the control keys becomes a place (inline, viewer, bar), each with its own prefix; `move_focus` and `cant_play` know it.
5. A pure `clip_away()`: workspace, then conversation or thread root, then `conversation_drawn()` or the thread pane shown, then the row in `shown_rows` or `shown_replies`, then its card drawn (13). Evaluated in `clip_poll`, true when it flips, so nothing else needs a redraw. Row lists kept from before a switch must not count.
6. `pause_unseen_clip` (`viewer/steps.rs:266`) goes: closing the large view plays on in the bar. `show_step` (`viewer/steps.rs:128`) frees only the clip it was showing.
7. Height sums that take the card's bottom for the window's (`composer_room.rs:54,60,87`, `rail.rs:45-54,130`) use one `State::card_bottom()` less the bar's height.
8. Low windows: `low_window` keeps the real window height; the bar's 44 comes out of the messages. The zoom200 test pins a minimum list height.
9. "Go to message": a thread's root played in the thread pane goes by `NoticeTarget::Conversation` with `thread_ts`, else `Message` with `Playing.thread`.
10. Motion: `fold_flips` (`folds.rs:23`), the last content kept until the fold has shut, then no element. At once on a workspace switch.
11. While away, a failed load, a too large file and a player failure toast through `toast_on_screen` (`intake.rs:29`).
12. Speed for voice, sound for video, as inline.
13. A clip whose card is folded or not drawn counts as away.
14. The bar is a `region` landmark labelled "Clip player", after the card, so F6 stops at it.
15. Paused with no bar: every way of leaving frees it, as today; scrolling away does not. Playing, loading or with the bar open none do, and `forget_clips` keeps the playing entry.
