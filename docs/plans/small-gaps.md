# Small gaps (piece 38)

User goal: the settings and small actions Slack's help pages describe and we lack. Casper is away: defaults below are taken and go in `docs/review-later.md`, one section per item. Deleted at close.

Out: deleting a channel, bulk archive, private link previews, name pronunciation, any new Slack write or call.

Rules for every task: logic in `slack-core` with tests, Rune only in `crates/app`, files under 800 lines, motion tokens only. Every new control has role, name, state, keyboard reach and ring, works at 200%, in a narrow window and in conversation windows. New settings are kept on this computer in `settings.json` (lenient load, tested), never sent to Slack. A setting takes effect at once in every window and workspace. Each task updates README, review-later and, where it says something new, windows.md or accessibility.md. New surfaces join `SCENES`.

UI check: no new screen. States and motion: rows that come or go fold as the VIP page's rows do; switches change text at once.

## T1 Message display switches (items 3, 4, 5)

Source: help 213893898 and 4406393601683. Page: Preferences > Messages, with the existing options.

- [ ] "Display information about who is currently typing a message", on. Off: no typing line under a composer, no typing mark in the sidebar, in any window, and nothing said by the screen reader. The line's room stays, so nothing jumps. Our own typing is still sent. Default, the page does not say; its words speak of others only.
- [ ] "Display color swatches next to hexadecimal values", on. A square swatch right after the value, never wrapped away from it. Counts: `#` and exactly six hex digits, no letter, digit, `_`, `/`, `#` or `&` touching it. Not in links, mentions, code or code blocks. Not `#abc` (looks like an issue number). Where message text is drawn (messages, threads, search results), not in one-line previews. Decorative for screen readers (the value is read). A thin border keeps white visible on white. A selection copies the text without extras. A rich text `color` element shows its value and the same swatch.
- [ ] "Display emoji as Unicode or plain text", off. On: a standard emoji is its Unicode character at text size (never large), a custom one is `:name:`. In messages, threads, search results, reactions and their tooltips. The composer, pickers, statuses and the sidebar stay. Reaction names for screen readers stay.

Tests: core finds hex values (edges above, several in one line, next to emoji and marks); typing line is empty when off and returns when on; emoji as text for standard, toned, custom, alias; settings round trip. App: each switch changes a drawn message; row heights stay right (measured list) after a switch.

## T2 Notifications page: exceptions and VIP sound (items 1, 6)

Source: help 360056534254 and 34963579361683. Page: Preferences > Notifications.

- [ ] Section "Exceptions to the defaults" below the defaults: every conversation with its own level or muted, muted ones included, sorted by name, channels first, then DMs. Each row: name (as the sidebar writes it), a group of three icon toggles in Slack's order: megaphone "All new messages" wording as our bell menu has it, mention, mute; then close "Reset to default". The active one is pressed. A temporary mute shows its "Muted until" label.
- [ ] Changing and removing use the writes of the bell menu (level and mute), with their guards, optimistic change and failure toast. Reset clears level and mute both. No new call.
- [ ] A conversation not known here (left, not loaded) is not listed. None: one line saying so. A row that goes hands the focus to the next row's same control, else the previous row, else the page's nearest control. Long lists scroll with the page, must stay fast with 300 rows.
- [ ] Menu "Notification sound (VIP messages only)" with the other sound menus. First choice "Same as other messages" (default), then the known sounds. A notification from a VIP uses it, whatever its kind; mute all sounds and "no sound for the open conversation" win over it. Batches pick as today.

Tests: core list (level only, mute only, both, temp mute, unknown, order), reset, VIP sound chosen per kind, VIP off, muted sounds, batch. App: change and remove by keyboard, focus after remove, empty state, sound menu.

## T3 Links (items 7, 8)

- [ ] Profile "more" menu: "Copy link to profile" after "Copy member ID", copying `https://<workspace>.slack.com/team/<user id>` with a toast like its siblings. Not documented in the help pages; the address is Slack's known one. Disabled when the workspace address is unknown, as Copy link does.
- [ ] `route_link` knows `/team/<U or W id>` of a signed-in workspace: the profile opens, in the workspace the link names (switching as a message link does) and in the window it was clicked in when that window shows profiles, else the main one. A person not known here loads as any profile; a failure shows as it does today. Any other `/team/...` goes to the browser.
- [ ] "Copy link" on the first message of a thread, in a window of that thread alone: adds `?thread_ts=<ts>&cid=<channel>`, so a click in that window stays there (`shows_link`). Everywhere else Copy link is unchanged. Also through its shortcut, if any.

Tests: core permalink and route (bad ids, other host, signed out, trailing slash, query, team form); app: menu copies, click opens the profile, thread window copy then click stays, main window copy unchanged.

## T4 Tabs under the header (item 2)

Source: help 32562841868307. Slack's tabs belong to the conversation and changing them changes them for everybody, by an undocumented write. Default: ours are per conversation, for you, on this computer; the dialog says "Only you see these changes."

- [ ] "+" menu: "Edit tabs" after the bookmark items, opening a dialog "Edit tabs" with the tabs in order, each with an eye toggle ("Hide Pins" / "Show Pins") and a way to move it by drag and by keyboard (follow Preferences > Navigation, reuse its component). Changes apply at once; "Done" closes.
- [ ] Messages cannot be hidden and stays first (its eye is disabled with a reason); Files and links and Pins can be hidden and swapped. Default, the page says only that every conversation starts with a Messages tab.
- [ ] Dragging a tab in the header reorders too, if the sidebar's or bookmark bar's drag can be reused; otherwise left out, noted in review-later.
- [ ] Hidden means not in the row and not in the header menu's overflow. When the row is folded or narrow the overflow keeps the chosen order, and "Edit tabs" is reachable from there. "+" is not a tab and always reachable. Hiding the tab that shows goes back to Messages. A command or link that opens Files or Pins still works.
- [ ] Kept per workspace and conversation in the store's `prefs` table (survives a cache reset as others there do); only conversations that differ from the default are kept. Unknown or missing tabs in a kept value fall back safely. In core: `HeaderTab`, `TabLayout`, in the view data for each open conversation, a command that sets it. A window of the same conversation follows.

Tests: core layout (default, hide, move, parse of damaged values, Messages fixed), kept across restart, two windows. App: hide, reorder by keys, overflow order, hidden shown tab, dialog a11y scene.

## T5 dropped

`in:` with a section name: the help page names it but gives no form, and sending it needs several `in:` in one query, whose meaning for `search.messages` nobody has checked (a wrong guess gives silently empty results). Needs a probe: filed as an issue at close.

## Close

- [ ] Review (two reviewers: T1+T3, T2+T4), fix wave, probe lines in live-testing for what only a real account shows, issue for T5, snaps, plan deleted, land.

## Log

Rulings after the plan review. They win over the text above.

T1
- Typing shows only under composers (channel, thread, Threads cards) and is never spoken: nothing to do in the sidebar or for speech.
- The typing switch goes in `Choices` (`core/on_view.rs`), filtered where the view builds `typing` (`core/model/view.rs`), and counts in `shows` of `set_choices` so it republishes.
- Swatch and emoji switches are app-side. Core always finds the hex ranges (no new field in `RowKey`), the app decides what it draws. Both switch through `change_row_heights` (`ui/compact_row.rs`); check that the search results list is measured again too.
- The swatch is an inline box glued to its value (`ui/inline.rs`), never placeholder characters in the text.

T2
- An exception is a conversation whose level differs from the default for its kind, or that is muted (also for a time). Labels are the bell's own words.
- "Reset to default" writes the current default level through the existing level write, and unmutes through the existing mute and temporary mute writes. No new value goes to Slack. Cost: when the default changes later, the conversation keeps its level and is listed again. Slack clears the entry instead. Goes in review-later.
- Pressing the active toggle does nothing. Active workspace only. The page stays a plain column: measure with 300 rows, virtualise only if slow.
- The VIP sound asks "is the author a VIP", not `ctx.vip` (that is false when VIPs may not break through a pause). "Same as other messages" is `Option::None`; "None" is a choice as in the other menus.

T3
- Copy link is never disabled today and stays so; only "Copy link to profile" is disabled without a workspace address.
- A profile link always opens in the main window (only it shows profiles), as the full profile. `LinkRoute::Profile` gets the team, and switches workspace as `Open` does.
- `permalink` drops the thread when root equals ts: build it explicitly when `window_thread() == Some(ts)`.

T4
- `core/sync/command.rs` is at 800 lines: split it first, in its own commit.
- "+" stays enabled where bookmarks cannot be changed (archived): only the bookmark items are disabled.
- Reuse `ListDrag`; take the step buttons and the spoken result of Preferences > Navigation into a shared helper, no copy.
- `TAB_KEYS`, the `shown <= n` thresholds and `pins_anchor` follow the layout; a hidden Pins hangs from the header menu button.
- Files opened by a command while hidden shows its tab as long as it is open.
- The command is in `acts_in`, the dialog in the conversation window's `popups`.
- Dragging in the header itself is left out.
