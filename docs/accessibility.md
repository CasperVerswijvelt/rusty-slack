# Accessibility

The bar for every screen:

- What takes a press has a role and a name, and says its state (selected, pressed, expanded, checked, disabled).
- Everything is reached by keyboard: Tab, the arrows of its group, or a listed shortcut.
- A focused control shows a ring or an active mark.
- Contrast is at least 4.5:1 for text and 3:1 for rings, marks and other parts that must be seen.
- A press target is at least 24 pt.
- A dialog has a name, keeps Tab inside, closes on Esc and gives the focus back to what opened it or to the message box. One that a conversation window opens shows in the main window, and closing it stays there.
- What comes by itself takes no focus. When it goes with the focus in it, or a control goes or is disabled by its own press, the focus goes to what it stood for, else to the message box (New message's field while that shows). Where there is none (a view, the search results, the "Files and links" tab) it goes to the first control of what stands there. A Threads card that goes with the focus in its box hands it to the card below.
- With Reduce Motion on nothing moves or scales, fades stay (`docs/motion.md`).
- Sentences for screen readers are made in `slack-core`, with tests.
- The pill over a message list you scrolled up in (`ui/latest_pill.rs`) is a button named "3 new messages below, go to them" or "Latest messages, go to them" (`slack-core`, `latest_pill`). Tab reaches it, Return or Space presses it, and the focus goes to the message box. It announces nothing by itself: "Announce new messages" already says new messages. In a window jumped into history, End on a focused message loads the latest page and focuses the newest message.

The tests that hold it, in `crates/app/tests`: `scenes a11y::` runs over every scene (`scenes/a11y.rs`: Rune's audit, roles and names; `scenes/a11y_reach.rs`: keyboard reach and the ring or mark; `scenes/a11y_dialogs.rs`: dialogs and Reduce Motion; `scenes/a11y_presses.rs`: a sample of buttons, one for each first word of a key, pressed by the keys leaves the focus somewhere), `scenes a11y::window::` runs them inside a conversation's own window, also at its smallest and at 200%, `system dialog_returns::` gives the focus back from each kind of dialog, `system window_a11y::` holds the keys in a conversation window, `settings contrast::` checks the colours and `rules motion_rules::` keeps Reduce Motion from being switched off.

To add a scene, write a function that sets the state up and add it to `SCENES` in `tests/scenes.rs`. The checks then run on it. For Reduce Motion, end the function right after the thing opens, without settling.

To add an exception, give it a reason that stays true, never "later": audit issues go in `scenes/a11y_known.rs`, a dialog with something on top of it in `ON_TOP` in `scenes/a11y_dialogs.rs`, and the reach check keeps its own list in `scenes/a11y_reach.rs`. An entry that no longer matches fails. The press check's list is `KNOWN` in `scenes/a11y_presses.rs`; each entry names a scene, where it is pressed to see that it still holds. What empties a box or changes a list from a menu is said: add it to the table in `tests/system/announced.rs`.
