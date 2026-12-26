# Sidebar, search and preferences (pieces 25 to 27)

Deleted at plan close. Branch `sidebar-search-prefs`. Scope: the six tasks below plus small fixes in touched code. Out: a store solution for #136 (branch viewer-files does it; merge main when it landed), Priority sort, hasmy:, creator:.

## Tasks

- [x] 0 Speed of `enter_in_lists_and_code_in_every_box_and_mode` (70 fresh apps, about 500 settles). Keep all 70 cases. Build one app per box and mode and reset the box between cases, or split into tests that run side by side, and look at the other fresh-app loops of `composer/enter.rs`. First profile one case: a slow step in the app is fixed in the app. Accept: same case table, before and after time in the report, no single test over about 20 s on a quiet machine.
- [x] 1 Sidebar "Active only": `Show::Active` in `core/src/view_sidebar.rs`, whole sidebar and per section, in the existing filter menus, header text like the other filters. Hides a row whose last activity is over 30 days old. Never hidden: unread, mentioned, starred, open, with a draft, unknown last activity. Default stays All. The time comes in as an argument. Tests: each exception, the 30 day edge, section choice against sidebar choice, remembered after restart; app: choosing it folds rows away with the existing motion and the open row stays.
- [x] 2 Unreads: a Sort and a Filter control in the header. Sort: Recommended (today's order: mentions first, then sidebar order; default), Same as sidebar, Newest first, Oldest first, Alphabetical. Filter: All, Channels, Direct messages, Mentions. Both apply before the cap of 25 groups, both remembered in the store prefs like `side_choices.rs`. With a filter on, "Mark all as read" covers only what the filter shows and its label says so. A filter that shows nothing while others are unread says so, with a way back to All. Tests: each order, each filter, cap after sort and filter, mark all under a filter, remembered.
- [x] 3 Members list: "Copy member names", one name per line as the list shows them, all members and not only those the find field shows, disabled until the list is loaded, a toast as for other copies. When the list is known to be cut off, the toast says how many were copied.
- [ ] 4 Search suggestions: `with:` (people), `is:` (thread, saved), `on:` and `before:`/`after:` (Today, Yesterday, and the like), `during:` (this week, this month, last month, this year, last year or what Slack reads), typing stays free. Same look and keys as from: and in:. First prove with core tests what each typed one sends; a name in `with:` must reach Slack in the form `from:` uses, `is:` unchanged. Fix what loses meaning.
- [ ] 5 Preferences, each at once, remembered in settings.json (absent field = today's behaviour):
  - a. Up arrow in an empty box: edit your last message (default) or move to the message list.
  - b. Default reminder time for "Tomorrow" and "Next week" (default 9:00), used by every reminder menu. Scheduled send keeps its own times.
  - c. Previews: two switches, link previews and file and picture previews, both on by default. Off = not drawn at all, no fold row; a file stays as a plain row that opens or downloads. Message text, forwarded messages, app messages and polls stay.
  - d. Font: app font or system font. Weigh in Rune first; more than a small change = left out with the reason.
- [ ] 6 Close: demo data, a11y scenes, snaps, README, review-later, live-testing, delete this file.

There is no search in Preferences today, so nothing to register.

## Defaults and rulings

- Unreads filter is by kind; Slack filters by sidebar section.
- "Active only" is a fourth choice next to All, Unreads, Mentions, so only one of them holds at a time.

From the plan review (paths under crates/):

- 1: `latest_ts` comes from `client.counts` and live messages, is None when unknown; a zero ts counts as unknown too. `ChannelRow` needs the last activity, `now` is passed in; rows age out at the next publish, no timer. A channel busy only in threads counts as inactive (accepted, note it).
- 2: groups are chosen and fetched when the view opens (`sync/views.rs:194`), so a changed sort or filter reruns `start_unreads`. Mark all under a filter is its own scoped command over every match, also past the 25; Shift+Esc stays global. "You're all caught up" only when nothing at all is unread.
- 3: core gives the full name list apart from the find field; disabled until every member is named; deactivated people as the list treats them; a separate flag for a cut off list.
- 4: `with:@Ann` is not parsed today and goes out as a plain word: add `Filter::With` with name pinning and `with:me`. `during:` reads only a year, YYYY-MM or a month (`core/src/search.rs:179`): core turns this week (from Monday), last week, this and last month, this and last year into ranges, inserted quoted; the date chip shows them. Enter on a complete value searches. Demo search understands `is:` and `with:`. Rows get their own icon, not the date one.
- 5a: only bare Up changes (to FocusNewest), Cmd+Up stays; the Cmd+/ list follows the choice.
- 5b: stored as HH:MM, half hour steps.
- 5c: `show_media` stays and means folded by default, off wins over it. Forward (`is_share`, `is_msg_unfurl`) stays, Unfurl (`from_url`, app unfurls too) goes, Bot stays. Files of every kind become the plain card in every message list, a picture still opens in the viewer from it. Measured row heights: follow `set_layout` (`app/src/ui/compact_row.rs:123`).
- 5d: small: `tx.set_font_families` drops shaped and measured text. Apply at start too (`app/src/main.rs:56`). Built.
