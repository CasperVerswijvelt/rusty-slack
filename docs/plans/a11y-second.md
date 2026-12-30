# Second accessibility pass, menus and pages

Branch `a11y-second`. Deleted before the last landing.

- [ ] Audit since 2026-12-25: messages, sidebar and rail, composer, media and dialogs, preferences and pages, announcements with contrast and zoom
- [ ] Compare menus and three Preferences pages with Slack's help pages
- [ ] Part 1: findings that block somebody, then the rest; rule tests extended
- [ ] Part 2: menu and page items that are small and useful
- [ ] Part 3: Threads view and extra windows, only when landed
- [ ] Close: drop this file, remove branch and worktree

Out: huddles, canvases, lists, Slack AI, workflow builder. Undocumented Slack writes stay off for real accounts.

## Findings and rulings

Audit of 2026-12-29 (source plus zoom and narrow snaps): 1 class blocks (Sent cursor silent, invisible Join button in the channel browser), about 35 hard, 25 polish. Tasks:

- [x] T1 Lists and cursors: one visible mark and `a11y_focused` for the keyed row in Drafts, Scheduled, Sent, Unreads, Activity; DMs and Later get arrows; sidebar top items say selected; names and roles of tabs, Recent, overlay, rail; a sidebar row that folds away hands its focus on
- [x] T4 What is seen and stepped over: channel browser Join, link colours in dark, clip track, table header fill, list-over edge, upload track, More at 200% with the clip bar, radio groups and tablists, emoji and GIF grids, bulk manage arrows; contrast table extended
- [x] Part 1 reviewed and landed (T1, T4)
- [x] T2 Controls that take themselves away hand the focus on: toasts, banners, filters, files, pending files, preferences; rule test presses each button in every scene
- [x] T3a Messages: sentence for block, table and card messages, ephemeral replies said, who reacted without a pointer, file names on file buttons, focus kept in rows
- [x] T3b Said when it happens: drafts, recipients, uploads, search, GIFs, PDF pages, hidden items, deleted message; errors as alerts
- [x] T5 Menus: menu bar (File, View, Go, Help), header More, row menu, wording
- [ ] Part 2 reviewed and landed

Left out on purpose: PDF page text for readers (L), order of the message menu (decided earlier), pages with only undocumented writes (time zone, contact sharing, discoverability).
