# Attachments, tables, low window list, pins, quit

Lands in two parts: A = tasks 1 and 3, B = tasks 2, 4 and 5. Tasks 1 and 2 run on branch `attachments`, 3 to 5 on `attachments-b` (own worktree), merged into `attachments` before each landing. Delete this file before landing.

Out of scope: file cards inside attachments, sorting or paging tables as Slack's data table does, charts.

Decide yourself: names, module split (files under 800 lines), spacing from the existing tokens. Defaults go in docs/review-later.md, one line each with `alt:` and `cost:`.

## 1. Pictures in attachments

Facts: `image_url`, `thumb_url` and the icons are already mapped and drawn for bot cards and unfurls (`core/src/rows/content.rs`, `app/src/ui/attachments.rs`). First snap demo app messages shaped like Slack's JSON and list what is really missing. Known gaps:

- [x] A card's `image` and an image block inside a card have no press, do not open the large view, and are not in its Previous and Next (`core/src/gallery.rs::of_rows`, `core/src/viewer.rs::for_picture`). Same fold key as the drawn one.
- [x] No alt text: large image and thumb take the attachment's title, else its fallback, else "Image"; section and context images take `alt_text`, with an image role. Icons beside author and footer are decoration beside a name: no label.
- [x] Image blocks in a forwarded message are links and its context images are dropped (`core/src/rows/attached.rs`): draw them as in a card.
- [x] Author icon only beside an author name, footer icon only beside a footer. With both image and thumb: only the large image.
- [x] Demo: `#app-controls` or a file of its own gets a bot card with large image, one with thumb, author and footer icons, one with an image block, one image without reported size. `demo:` keys only.
- Hosts: other hosts go through Slack's image proxy without cookie; only `*.slack.com`, `*.slack-edge.com`, `*.slack-files.com` get the cookie; no token anywhere. Keep that; a test pins it for these four fields if none does.
- User goal: see and open the picture an app posted. States: loading (box reserved), failed (as other pictures), folded, unknown size. Opening flies as other pictures do.
- Tests: gallery lists card images and card block images in drawn order; names; forward keeps image blocks; app test: press and Enter open the large view, row height equal before and after the picture is in.

## 2. Tables

Block `table`: `rows` (at most 100, 20 cells), first row is the header, cells `raw_text`, `raw_number` (`text`, else `value`), `rich_text`; `column_settings` `align` (left) and `is_wrapped` (false). `data_table`: `caption`, `rows` (at most 201), `row_header_column_index` (0), also `action_cell` (its `fallback`, else the button's text, as text). A table can also sit in an attachment's `blocks`. Unknown cell or shape: as text, as today.

- [ ] slack-api: `Block::Table`; store record (bump the cache version if old rows would misread); core `BlockRow::Table` with columns (align, wrapped, width in pt made in core from the text, about 60 to 280), rows of cells as spans, total row count and screen reader sentences. `message.text`, search, copy, previews and notifications keep the row lines of today.
- [ ] app `ui/table.rs`: header row bold on a tint, hairlines, rounded edge, alignment, cut cells on one line with an ellipsis, wrapped cells wrap; wider than the message: scrolls sideways inside its box, the page does not. Links and mentions in cells work.
- [ ] The first 10 data rows show; "Show N more rows" adds up to 50 a press and "Show fewer rows" folds back, eased as an expanded text card. Measure a 200 x 20 table against the frame times in docs/measurements.md; a smaller step if a scroll frame passes 16 ms.
- [ ] Keyboard: a table that scrolls sideways is a Tab stop with a ring, Left, Right, Home and End scroll it. Screen reader: table, row and cell roles if Rune has them, else a group "Table, 5 rows, 3 columns" and a row sentence "Header: value, ...".
- Tests: parsing (each cell kind, short rows, unknown parts), text lines unchanged, core rows and widths, fold steps; app: keyboard scroll, expand. A scene in the a11y scenes. Demo: a small table, a wide one with alignment and wrapped cells, a 100 row one.

## 3. Home's list in a narrow window

Rune hides the sidebar when the message column would be under `split_main_min()` and leaves `is_open` true, so the toggle does nothing visible.

- [ ] While it is hidden for lack of room (or closed in a window that lacks it), Cmd+Shift+D and a "Show channel list" button at the start of the main header show the list over the messages, from the left, at its own width but never wider than the window less 48 pt. Shown again: it closes. A window grown wide enough closes the overlay and docks the list.
- [ ] Esc, a press outside, the shortcut, or choosing a conversation or view closes it. Menus, dialogs and popovers opened from it (Add channels, a row's menu, a section's) work, and closing one of those does not close the list. Focus goes to the selected row on opening and back to where it was on closing; after choosing a conversation, as today. Tab stays inside. Name and role as a dialog-like region.
- [ ] Fades through the existing tokens; Reduce Motion: fade only. F6 treats it as it should: no landing on a hidden list.
- User goal: reach every channel and its actions at 200%. States: open, menu on top, a long list scrolled, window resized, workspace switch (closes).
- Tests: shortcut opens and closes, Esc and outside press, choosing closes, focus in and back, row menu above it keeps it, growing the window docks it. Scene for a11y. Remove the "Defect, open" line in docs/review-later.md. Snaps at 200%: list, row menu, Add channels, VIP rows.

## 4. Pins (#137)

`pins.list` answers do not add the line; `messages.pinned_to` does, and it is stored. So reproduce first (first open of a channel in the demo with a slow core, `scripts/gate slow`), name the cause, then fix it.

- [ ] On a first open with a cache or with history from the source, the first view has every "Pinned" line that the history answer or cache knows. Nothing kept twice.
- [ ] A line that does come late (live pin, stale cache) does not move the row being read: at the end of the list the newest rows stay, scrolled up the top visible row stays.
- Tests: the reproduced case; late change keeps the row in place. Commit says `Closes #137`.

## 5. Quit with a full disk

- [ ] A quit through Cmd+Q, menu, tray or window close, and system quit where Rune allows, tries the write first (`flush_drafts`). If text (draft, edit, unsent message) is still unwritten because the disk refuses, the quit is held and a confirm dialog shows: title "Some text isn't saved", body one sentence with the count and that the disk is full or can't be written, "Try again" (default) and "Quit anyway". Esc cancels and keeps the app open. Try again quits when the write works, else the dialog stays and says so.
- [ ] A hidden or tray-only window is shown first. A second quit while it is open does not stack a dialog. Logout: hold only where that does not block the system's own way (Windows never). No dialog in any other case, also not when the core thread is slow. Rune: `App::on_quit_request` with `QuitResponse::Defer`; `tx.quit()` skips it.
- Tests: core says what is unwritten on a full disk (`Store::limit_pages`) and not otherwise; app: quit held, Quit anyway quits, Try again after room quits. Scene for a11y. Update the line in docs/review-later.md.

## Rulings

- Casper is away: every question takes what Slack does, else the smallest reversible default.
- Hosts: `media_key` sends only `files.slack.com` and `slack-imgs.com` direct, everything else through the proxy; the three suffixes are the client's cookie rule. Do not widen either.
- Unsized pictures: the viewer needs a size (`viewer.rs:360`). Take it from the loaded picture if that is a small change, else such a picture is not pressable, noted in review-later.
- A thumb opens and joins Previous and Next when Slack gives its size (`thumb_width`, `thumb_height`); without one it does not press.
- The overlay shows whatever list the side column holds (Home, DMs, Activity, Later) whenever it is hidden for room, with the button on every main pane header.
- Pins: the demo stores `pinned_to` at creation (`demo/source.rs:113`), so a test source whose history omits it while `pins.list` has it may be needed. Confirm the cause first. If history really can omit it, keep the pins with the cached channel and have them in the first view.
- Quit: every quit path goes through `request_quit` (keys.rs:512, background.rs:14, ui/tray.rs:138, tray.rs:224); only "Quit anyway" and a done Try again use `tx.quit()`. A close that would quit keeps the window and shows the dialog. Session end (logout, shutdown) is never held: write and go.
- Replace the "A table is a line per row" and "Quit with a full disk" lines in docs/review-later.md.
