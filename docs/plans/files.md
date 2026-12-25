# Files (roadmap piece 14)

Branch `files`, worktree `.claude/worktrees/files`. Dropped before each landing (kept as an uncommitted copy in the scratchpad, `files-14-plan.md`).
Two landings: part 1 (T1 to T4), part 2 (T5 to T9). One review per part.

User goal: find, read and share what was posted in a conversation without leaving the app, and post a piece of code as a snippet.

## Scope
In: channel "Files and links" tab; Files view filters, search, paging and row actions; previews of text, snippets and PDF; create a snippet; small fixes in touched code.
Out: syntax colours (needs a large crate), editing or deleting a snippet, canvases and lists, a search box in the channel tab, `thumb_pdf` pictures, PDF pages outside macOS (opens in the system viewer after a download, as now), type filter in the search results.

## Facts
- `files.list` (documented): `channel`, `user`, `types` (all, spaces, snippets, images, gdocs, zips, pdfs), `ts_from`, `ts_to`, `page`, `count`. `paging {count,total,page,pages}`. Sort order not stated: we sort by `created`, newest first.
- `files.getUploadURLExternal` documents `snippet_type` ("Syntax type of the snippet being uploaded", example python; error `unknown_snippet_type`; error `snippet_too_large`, 1 MB). Type ids are the documented `filetype` values of the file object. So the type can be set with documented calls.
- File object: `mode` (hosted, external, snippet, post), `preview` (a few truncated lines), `lines`, `lines_more`, `preview_is_truncated`, `shares.{public,private}.<channel>[].ts/thread_ts`, `permalink`, `is_external`.
- `search.files` has `query, page, count, sort, sort_dir`; already used by the dated search orders. `search.messages` with `has:link in:` already works in the search results.

## Rulings and defaults (all reversible)
- D1 The tab replaces the message list and the message box of the main pane, as in Slack; header, bookmarks bar and thread pane stay. Changing conversation, a jump to a message, or Cmd+F style find returns to Messages. The tab is per window, not saved.
- D2 Files and links are one list, newest first, no sub filter. Two paged sources (files.list with `channel`; search.messages `has:link in:<channel>` sorted by time) are merged; an item is shown only when no source that has more pages could still hold a newer one. One source failing shows the other one, with a "Couldn't load links. Retry" or "Couldn't load files. Retry" line.
- D3 A link row per distinct http(s) URL per message. Title from the message's unfurl when there is one, else the URL without scheme; second line: host, sender, date. Links to Slack messages and files of the workspace, mentions and mailto are left out.
- D4 Row click: file opens as the Files view does now (part 2: opens the large view when it can show the kind; pictures do so from part 1). Link click goes through the app's `follow_link`. Buttons on hover plus a "more" menu: Open, Download, Share, Copy link, Jump to message. An action that cannot work (no permalink, not found) is disabled.
- D5 Jump: `shares` of the entry for this channel (newest share) when present, else `files.info` on demand, then the app's existing jump. Nothing found: toast "Couldn't find the message". From the Files view the first share that has a conversation the app knows.
- D6 Share sends the file's permalink (or the link) as a normal message with the documented `chat.postMessage`, chosen in the app's existing forward or share dialog. No undocumented share call. The recipient sees the file through Slack's unfurl.
- D7 Files view filters: type (one of Images, PDFs, Snippets, Archives, Posts, Google Docs: the documented ids only), person (one). Without search text: `files.list` with `types` and `user`. With text: `search.files`, sorted by time, person as `from:<@id>` the way the search filters write it; the type is then matched on each result, loading further pages until 20 matches or 5 pages per step. Filters are not saved; they reset when the app closes.
- D8 50 per page, next page when the last 10 rows come near. A reload keeps the rows. A changed filter or text drops late answers of the old one (sequence number, as `Files.seq`).
- D9 Empty states: "No files yet", "No files or links in this conversation yet", "No files match" with a "Clear filters" button.
- D10 Text kinds: `mode` snippet, `text/*`, or a filetype in the code class, with a size of at most 1 MB for the large view and for "Show more". Larger: the card stays and the large view is not offered (download only). HTML files count as text: they are shown as source, never rendered.
- D11 In a message: header (name, kind, actions), the first 5 lines of `preview` in monospace, no wrap, each cut at 400 characters; "Show N more lines" (or "Show more" when the count is not known) loads the file and shows up to 100 lines, then "Open to see all N lines". "Show less" folds. No `preview` in the answer: a card whose click opens the large view; nothing is fetched by itself.
- D12 Large view text: monospace, line numbers, wrapped, virtual list; a line over 2000 characters is split over several rows. Decoding (UTF-8, UTF-16 with a byte order mark, else lossy) and splitting run off the UI thread. At most one text is held, dropped on close. Header actions: Copy all, Download, menu as for pictures. No zoom.
- D13 PDF on macOS: PDFKit (not CoreGraphics alone, which leaves out form fields, stamps and comments) draws one page at a time as a picture in the existing large view (zoom and pan as pictures); page buttons, Left/Right, "2 of 14". File at most 50 MB, on disk, opened by path. Longest side 2400 px (at most 23 MB a page), at most 2 pages held. Drawn by a child process, the app itself started with a hidden argument: one for each open PDF, ended on close, after 15 s without an answer or over 1 GB. Protected or broken PDF: "Can't show this PDF" with Download. New crate `crates/pdf` (like `crates/camera`: isolates the unsafe calls, no Rune), using `objc2-pdf-kit`, `objc2-foundation`, `objc2-core-graphics` and `objc2-core-foundation`, pinned `=0.3.2` like the ones in use, licence Zlib OR Apache-2.0 OR MIT.
- D14 Create a snippet: Cmd+Shift+Enter (Ctrl on others) in a message box, and "Create a text snippet" in the + menu. Dialog: Title (optional), Type (list; default Plain text), Content (monospace, several lines). "Create" is disabled while the content is empty or over 1 MB. It goes into the conversation or thread of that box. Text already in the box is copied into the content and leaves the box only after the snippet is sent and only if unchanged. Closing the dialog keeps its text until it is sent or the app quits. Errors show in the dialog and keep the text.
- D15 File name: the title, with the type's extension added unless it has it; no title: `Untitled.<ext>`. `unknown_snippet_type`: ask again once without the type, so it goes out as a text file with the right extension.
- D16 No answer to the last call (it may have been posted): no automatic retry; the dialog says "Slack did not answer. Check the conversation before you try again."
- D17 A snippet cannot be made where no message can be posted (same rule as attaching files), nor in the New message pane.

Decide yourself: spacing within the existing row and card components, wording of tooltips, module names.

## Tasks
Every task: tests first, `cargo fmt`, clippy clean for touched crates, commit on `files`.

### [x] T1 API and core of the Files view
Files: `slack-api/src/methods/channels.rs`, `types/channels.rs`, `core/src/{source.rs,files.rs,sync/files.rs,sync/command.rs}`, demo source, fixtures.
Interfaces: `FilesQuery { channel, user, types: Option<FileTypes>, page, count }`, `files_list(&FilesQuery)`; `FileEntry` gains `mode`, `shares: Vec<FileShare { channel, ts, thread_ts }>`; `FilesFilter { kind: Option<FileKind>, person: Option<PersonRef>, text: String }`; commands `FilterFiles(FilesFilter)`, `LoadMoreFiles`, `JumpToFile { id, channel: Option<..> }`, `files.info` if no share is known. `FileItem` gains what D4 needs (permalink, openable picture). Person options come from the same core source as the search picker, without a `FilterEdit` tied to the query text.
Tests: query params sent only when set; shares parsed from public and private; filter change drops a late answer; next page appended once, no duplicates, stops at the last page; text plus type loads on until 20 matches or 5 pages; error on page 2 keeps page 1; jump uses shares, else files.info, else toast; demo filters work.

### [x] T2 Core of the channel tab. Model: opus
Files: new `core/src/channel_files.rs`, `core/src/sync/channel_files.rs`, command, view state, demo.
Interfaces: `ChannelTab { Messages, Files }` in the view state, `Command::SetChannelTab`, `LoadMoreChannelFiles`, `RetryChannelFiles`; `ChannelFilesView { status, rows: Vec<ChannelFileRow::{File(FileItem), Link(LinkItem)}>, files_error, links_error, more }`; a pure `merge` with the horizon rule of D2; link extraction from a found message through the existing parser.
Tests: merge order and horizon with uneven pages; one source ends or fails; duplicates of a URL in a message; excluded links; switch of conversation drops late answers and resets the tab; a jump returns to Messages; live `file_shared` or a new message with a file refreshes an open tab once (coalesced); deleted file leaves the list.

### [x] T3 UI of the Files view
Filter row reusing chip, picker and list parts of the search controls (decouple what is tied to `FilterEdit` rather than copy it), search field as `find_field`, row hover actions and menu, paging, states of D9, Esc order: closes picker, clears text. Share through the existing dialog. Snap scenes: files filtered, picker open, no match.
States: empty, loading, loading more, error, error on more, long names, narrow pane. Motion: row changes as other side lists.
Tests: filter by type then person sends the filter; clear filters; row menu disabled items; share posts the permalink; keyboard reach.

### [ ] T4 UI of the channel tab, docs of part 1
Header tab works (also in the kebab of a narrow pane), `aria`-like selected state as Messages, content swapped through `ui/switcher.rs`; message box hidden; keys that act on messages do nothing there; focus returns to the box on Messages. Snap scenes: tab, empty tab, one source failed, narrow. README, live-testing, review-later, channel-header reference.
Tests: tab switch, Messages returns with its scroll position and draft kept, load more on scroll, row actions, narrow kebab.

### Landing 1: review, fix wave, land, plan dropped

### [x] T5 Core of text previews
`File`/`FileRecord` gain `mode, preview, lines, lines_more, preview_is_truncated` (preview stored cut to 5 lines of 400 characters); store version as the repo does it; `FileRow.text: Option<TextPreview>`; `sync/text_files.rs`: load by file id with the 1 MB limit, HTML allowed only for a file that is HTML by type (a login page for another type is an error), decode and split off thread; expanded state per file, bounded: at most 20 expanded texts of 100 lines held.
Tests: limit, HTML rule, decode kinds, line splitting (CRLF, one 1 MB line, empty file), eviction, late answer after close.

### [x] T6 `crates/pdf`. Model: opus
`Pdf::open(&Path) -> Result<Pdf, PdfError { Protected, Broken, Unsupported }>`, `page_count()`, `render(page, longest_px) -> Result<Rgba, PdfError>`; honours rotation and crop box, white background; size arithmetic checked; other systems `Unsupported`, and a const `AVAILABLE`. Tests with small PDFs built in the test (macOS only): count, size, rotation, a coloured rectangle at the right place, broken, protected, absurd page box. Memory: 200 renders in a loop keep the resident size flat (ignored test, number reported).

### [x] T7 UI: text in messages and the large view
D10 to D12. Large view gets a content kind (picture, video, text, pdf) instead of more flags. Files view and channel tab rows open it too. Motion: tokens as pictures; expanding eases the row through `row_growth`. Scenes: snippet in message, expanded, large text.

### [x] T8 UI and core: PDF in the large view
D13. Core decides page state and commands; pages drawn off the UI thread; a page change drops late renders. Scenes: PDF page (macOS). Measure memory with a 50 page PDF, paging through all: report numbers.

### [x] T9 Create a snippet: core, then dialog. Model: opus
`get_upload_url(filename, length, snippet_type: Option<&str>)`; `core/src/snippet.rs` (types table id, label, extension; file name rule; limits), `sync/snippet.rs` (send, cancel before the last call, D15, D16); shortcut table, + menu, dialog. Demo support. Scenes: dialog empty, filled, error. Docs of part 2, probe notes.
Tests: name rule; unknown type asks again once; failure at each step keeps text; no second post after an unknown outcome; thread target; box text removed only if unchanged; shortcut in both boxes.

### Landing 2: review, fix wave, land, plan dropped, cleanup

## Log
Plan review (0b1a0c7): buildable. Its corrections below win over the text above.

### Corrections
- P1 The message list stays mounted under the tab with `hidden(true)` as `thread_full` does (`ui/window.rs`); `conversation_visible()` is false while the tab shows, so nothing is reported read or `ViewedLatest`. Esc mark read too.
- P2 A viewer opened from a list has no message: Download goes by file id through a lookup that knows Files, the open search and the channel tab; on close the focus returns to the row; it opens with a fade, no flight.
- P3 `in:` is written by `search_ui::prefill_of`; empty (group DMs) means no links query at all: files only, with the line "Links are not listed for group messages". Matches of another `channel_id` are dropped. Strip the highlight markers with `search::highlight` before parsing.
- P4 PDF files get their own pinned slot in the disk cache next to the clip one.
- P5 `files.info` is new everywhere (slack-api, source trait, client, session, demo, fakes).
- Link title: the `<url|label>` label, else the URL without its scheme. No unfurl title.
- Merge: sort by `created` or message time on every page; horizon is the oldest seen of a source with more pages. Search pages are 20, file pages 50.
- `file_deleted` is parsed new (gateway `events.rs`, core `realtime.rs`). `file_shared` without a channel is ignored. A live change reloads page 1 once, coalesced.
- Tab state: per workspace, back to Messages on a conversation change, on clicking the open conversation, on Cmd+J and on a jump; not in the history; kept under a view or search opened over it. While it shows: Cmd+O and file drop off, message box and join bar hidden, message keys and react key do nothing.
- External files (Google Docs, posts): open in the browser, Download disabled.
- Search result rows keep today's look and click; new actions come by a parameter.
- A finished download: Open and Show in Finder in the row menu, status text stays.
- Share: `forward.rs` gets a subject enum (message or link) and `Command::ShareLink { to, url, note }` through `chat.postMessage`.
- Text search in Files waits the existing search delay; Return runs it at once.
- Large text: wheel scrolls, a press on text does not close, copy works over rows. `preview` is plain text.
- PDF: natural size is the drawn pixels, zoom up to 100% of them, no rotate, Left and Right change the page.
- Snippet: own `ui/snippet_modal.rs`; own method `get_snippet_upload_url` (the old one unchanged); unknown outcome follows `Doubt` in `sync/recording.rs`; from a rich box only the plain text; attached files stay in the box; the key does nothing in the edit box; text kept in memory per message box; 1 MB is 1,048,576 bytes.
- New app state in its own structs; new scenes and tests in new files; nothing but a call added to `intake.rs`, `composer.rs`, `scenes/shell.rs`.

### Order
T0 moves only: demo files to `demo/slack/files.rs`; a nested `FilesCommand` in its own file; `view/files.rs` out of `view.rs`; `header_tabs.rs` out of `channel_header.rs`; banners out of `messages.rs`; `viewer.rs` to `viewer/{mod,controls}.rs`.
Track A (this worktree): T1a, T1b, T2a, T2b, T3a, T3b, T4, landing 1.
Track B (branch and worktree `files-2`, from T0): T6, T9a, T5, T7a; then main merged in after landing 1, and T7b, T7c, T8, T9b, landing 2.
