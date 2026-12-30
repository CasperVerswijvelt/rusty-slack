# Piece 35: leftovers in Preferences, search and accessibility

Out: app language, "Check for updates", auto-update, anything needing a real account, a Rune bump,
closing a dialog opened from a conversation window returning there. No product questions go up:
the defaults below stand and are noted in `docs/review-later.md`. Deleted by the last commit.
Look: everything uses shared Preferences rows and tokens, judged on demo snaps (no device needed).
Decide yourself: spacing, exact helper names, where a test sits in its group.

## [x] 1. Toolbar and an open edit box
Goal: a hover toolbar never covers any control of an open edit box, in the message list, the thread
pane, Threads cards and conversation windows.
Files: `app/src/ui/message_actions.rs` (`toolbar_top`, `layout_top`), `core/src/toolbar_place.rs` (`toolbar_rise`).
Default: the toolbar of the row right below an edited row does not rise above its own row's top; its
bridge, row raise and keyboard scope follow the same number. Check the row above and rows with
something in between as well. Compact and clean.
Test: one app test over the panes: hover the row below an edited one, the toolbar's rect does not
meet the edit box's rect, and Save takes a press.

## [x] 2. Contrast in the sidebar, rail and top bar for custom and imported themes
Goal: text 4.5:1 and markers 3:1 on the ground they are really drawn on (blended with hover,
selection and muted opacity). Surfaces the user chose stay; text and markers move.
Files: `core/src/theme/{mod,custom,tests}.rs`, `app/src/ui/theme.rs`, users in `sidebar.rs`, `rail.rs`, `nav_bar.rs`.
States: plain, unread, muted, hovered, selected, muted+hovered, muted+selected; light and dark; both
sidebar switch positions; Increase Contrast. Title bar text, icons and search field; the rail's captions, tiles and dots.
Default: a count pill keeps its colour, since its number has 4.5:1 inside it; the ring and dots count as markers.
A muted row must stay visibly weaker than a plain one wherever the 4.5 leaves room.
Test: first the failing one, over a spread of themes (greys, saturated, near black, near white, published imports).
The built in presets and Aubergine draw as before.

## [x] 3. Spell check language
Slack (help 215058658): macOS follows the system's own spelling settings; Windows takes several
languages; Linux picks from a drop-down; detection is automatic by default.
Files: `core/src/settings.rs` (`spell_languages: Vec<String>`, empty = Automatic), `app/src/ui/prefs/messages.rs`, `spelling.rs`; `rune::spell::{available_languages,set_languages,language_name}`.
Under "Check spelling": Automatic, or a pick of installed languages (several). Shown only when the
system lists any (so not on macOS), disabled when Check spelling is off. A saved language that is gone counts as not
chosen but stays saved. Applied at start and on change.
Tests: core: old settings load as Automatic, and which languages apply given saved and installed.
App: the choice with an injected list, and hidden with an empty one.

## [x] 4. Advanced page (before 3's and 5's rows are placed)
Slack documents on Advanced: the Enter key, Input options, Search options (left out channels), Other
options (leave running in the notification area), Download location.
Default: Advanced replaces General and is the last page: the Enter choice, Search options, then the tray, Start at login and Downloads folder.
Messages keeps a line where the Enter choice was that leads to Advanced. All `open_prefs*` callers keep
reaching the right page. No Preferences search or deep link exists.
Test: extend the existing page test: the moved controls are on Advanced and the line on Messages opens it.

## [ ] 5. Channels left out of search
Slack (help 4402305240723): Preferences, Advanced, Search options, "add any channels you'd like to
exclude from your search results". Slack says nothing on how results tell. Its account preference is
probably `search_exclude_channels` (slack-go): never written; a probe in `docs/live-testing.md`.
Files: `core/src/settings*` (`search_excluded: BTreeMap<team, Vec<channel id>>`, tolerant load), `core/src/search_state/*`, `app/src/ui/prefs/*`, `app/src/ui/search_results.rs`.
Defaults: hides messages and files; a file only when every place it is known to be shared in is left out. The
Channels and People tabs are untouched. A search with `in:` naming a left out channel shows it. The line
above the results says how many loaded results are hidden, with "Show"; showing lasts for that search and offers "Hide". A page
that is hidden whole never reads as "No results": the line shows and the next page can load. Changing
the setting applies to results on screen. A channel no longer known shows by a plain fallback name and can be removed.
States: none left out (empty line), long list, names that are long, 200%, narrow window. Adding and removing are announced and keep the focus sensibly.
Tests: core: filter, count, `in:`, whole page hidden with more to load, per workspace, old settings. App: one flow, hidden line then Show.

## [x] 6. PDF page text for screen readers
`crates/pdf` uses PDFKit in a child process; `PDFPage.string` gives the text. Send it with the page over the wire,
bounded (length capped, control characters out), and set it as the description of the page's image in the viewer. Build
only under about 200 production lines with no new dependency (an objc2 feature flag is fine). Sentences
("Page 2 of 5", no text on the page, cut off) in `slack-core`. Off macOS there is no PDF drawing, nothing changes.
Tests: core sentence and bounding; crates/pdf: text of a fixture page through the drawer.

## Order
Worktree A: 1, then 4 with 3, then 5. Worktree B: 2, then 6. B merges into `prefs-rest-2`; one review, one full gate.
Docs per task: `review-later.md`, `accessibility.md` or `slack-themes.md` where they say otherwise, README features.

## State
Main is red at b13680f6 (two CI tests, fixed by another agent): do not push to main until the feature session says so.

## Rulings after the plan review
Task 3
- Core drops saved tags with no exact match among the installed ones (case and `-`/`_` ignored) before `set_languages`: Rune would fall back to the base language. An empty list means the system's languages.
- Automatic plus one checkbox per language. The first check leaves Automatic, unchecking the last returns to it. Edits keep saved tags that are not installed.
- The list is read once, when Messages is first shown, and kept in `State` (tests inject it).
Task 4
- Only the Enter choice leaves Messages, not "Up". `ui/prefs.rs` refreshes login and folder by the name "General": move to Advanced. Tests use `prefs-nav-general`.
- The line on Messages switches the page and puts the focus on Advanced in the side list.
Task 5
- Next page asks itself only when the last answer added a visible row, else a "Load more" button. Otherwise every page is fetched.
- Tab counts stay Slack's totals; the line says "N loaded results hidden". With nothing visible the spoken line is the hidden one, not only the total.
- The excluded set gets a generation in the row cache keys of messages and files; `paging` resets when it changes.
- A file keeps all its places (`channels`, `groups`, `ims`, `shares`), not the first. No known place: visible.
- Settings reach core per workspace through a command of their own, sent at workspace start and on change.
- Picker: the pattern of `prefs/vip.rs` (field, matches, list), fed by a core function over all joined channels, not `jump_items()`.
- `in:` counts when not negated and its name matches, case ignored. "Show" lasts while the query text is the same, also through sort, tab and reopening.
- Files view, "Files and links" and "Drafts & sent" use search underneath and stay unfiltered; so do `match_in` and `file(id)`.
- Unknown channel: "Unknown channel" with Remove. It is a preference, not a search filter (decisions 2026-12-24).
Task 6
- After the pixels: a TEXT message with length and a cut flag, same deadline; the parent refuses a length over the cap (4,000 characters, cut in the child). Control and bidi characters out, newlines stay.
- Kept on `Rgba`, then `PdfPicture`: only the current page. Never in `Debug` or logs. Numbered from `picture.page`.
