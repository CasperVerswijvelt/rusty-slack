# UX and motion pass

Goal: the app feels like one finished whole inside Slack's own look. In scope: known leftovers, defects
from a structured critique, copies of one component that drifted. Out of scope: new features, new looks,
taste, screen reader names and keyboard reach (branch a11y-2), and the sidebar filter, Unreads view, search
suggestions and Preferences (branch sidebar-search-prefs).

Paths: U = crates/app/src/ui, C = crates/core/src. One commit per task, tests first, tasks run one by one.
Tests follow the repo rule: behaviour, focus and jumps, not colours or layout constants.

Dropped, fixed on main already: Shift+Enter while the Aa strip folds (40d9c52d), rows gliding on return to
a channel (04cf2feb).

- [x] T1 `Model: opus` Kept work.
  a) An open edit survives a quit as it survives a channel switch. Own store table (the drafts table feeds the
     Drafts list), kept over a schema bump as drafts are, one save path beside `SaveDraft` with the same
     debounce and flush. Restored closed into the parked edits; the selected channel's opens. Save, Cancel,
     a deleted message and sign out remove the row. The edit keeps its workspace.
  b) After a start in the background, restored files of any box (New message and channel drafts) wait until the
     window is open and their box shows.
  Tests: edit reopened after a restart with its text; row gone after save, cancel, delete; a closed window
  uploads nothing, opening it uploads once.
- [x] T2 Jumps and states.
  a) List 5, 20 and 30 pt from its end, late bookmarks bar, then a save (saved toggle, and an edit): the last
     row does not move. Reproduce first, drop when it holds.
  b) A drag in the resting search bar selects text. The menu still opens on a click.
  c) A jump to a channel not yet named shows a neutral state, no box and no Join bar, until Slack answers; an
     answer that fails must not leave it stuck. The swap follows docs/motion.md.
- [ ] T3 Conversation and pages.
  a) The stuck day chip hides the hover toolbar in a narrow pane (U/day_chip.rs:94): the toolbar is on top and
     clickable, the chip still shows over the row's text.
  b) Loading rows sit 0 pt under the header line (U/messages.rs:250, U/views/mod.rs:434): the real rows' top padding.
  c) Search results and New message headers are 86.3 tall, other pages 48 (U/search_results.rs:117,
     U/new_message.rs:468): `VIEW_HEADER_H`.
  d) The People note is cut in a narrow window (U/views/people.rs:255).
  e) Closing a thread from the DMs view with nothing focused lands on the star: the composer takes it (U/commands.rs:374).
  f) Esc in the rail's More menu leaves nothing focused: back to its button.
- [ ] T4 Wording. Labels sourced in docs/reference stay as they are.
  a) Failures: "Couldn't X. Try again." everywhere, not "Could not", and "Can't reach Slack.".
  b) One ellipsis character, not three dots, save sourced labels ("Reply...", "Jump to...").
     Rule test for a) and b).
  c) Footers: "Loading more…". No dots on Delete file: like Delete message.
  d) One name per thing: "Create channel", "Create section", "Forward message", "Delete file?", "Plain text".
  e) Sentence case on buttons without a sourced capital.
  f) Short dates are "Dec 14" everywhere, from one helper; sourced long forms stay.
- [ ] T5 Loading and failure: one component for a failed load (text, colour of the views, `retry_button`
  "Try again") in views, details, channel browser, group, profile, GIF picker, popover, files and pins.
  Errors of a form stay red.
- [ ] T6 Dialogs: one field height and font; one close X (`modal::glyph_button`, tooltip "Close"), also on Add
  people and Posting permissions and channel details; `MODAL_PAD_X` and top padding; block gap 15; Add link
  footer gap; one search field helper for the lists; a status is one line in its field; Clear filters is
  the link everywhere.

Defaults: the Mac app menu keeps "Settings…" (Mac convention). A value recorded in docs/reference or
docs/decisions.md wins over a finding. Anything that would change an approved look goes to
docs/review-later.md in one line. A file of the two other branches is touched only by one-line edits.

Rulings after the plan review (they win over the task text):
- T2 b) the menu opens on release when nothing got selected. c) the swap from the neutral state is instant
  (docs/motion.md: opening a channel is instant, bar or box); a failed answer shows what shows today.
  d) added: a workspace that is not the active one also holds its selected channel's draft files at start.
- T3 a) where they would overlap, the toolbar drops below the stuck chip; the paint order stays and both stay
  clickable. b) the padding of a real row with a header. e) without a composer the focus stays as today.
- T4 a) "Try again." only where retrying can help; the sourced rename failure stays. b) the rule test scans UI
  string literals of app and core, not tests, demo data or logs. d) the title stays "Delete file", like
  "Delete message". e) sourced capitals stay: Save Changes, Add an App, Leave Channel, Archive Channel, Clear
  Search, Start a Call. "Record audio clip" and "Voice clip" stay.
- T5 upload tiles and failed messages keep "Retry"; the GIF picker keeps its two lines.
- T6 fields are 44 tall with 15 text (recorded). Channel details keeps its 36 close button, sharing glyph and
  tooltip. Add link: 24 above the footer in total. The gap of 15 is between body blocks only. No new search
  field helper: only the two identical fields (Manage channels, Shortcuts) share one, icon sizes align.

Open questions: none.
