# VIPs and custom emoji (piece 18)

Branch `vip-emoji`, worktree `.claude/worktrees/vip-emoji`, from main 9d9f9932. Deleted at close.
Tasks run one after the other in this worktree (one build at a time).

## Checked against main

- Default skin tone and one-click reactions exist in Preferences (`ui/prefs/emoji.rs`): item 3 dropped.
- VIP: nothing exists. `emoji_changed`: not handled. Adding an emoji: nothing exists.
- Item 4: the bug exists for mute, notification levels, keywords, schedule, pause, resume and sort. Star and
  section moves look guarded (write counter in `sync/section_writes.rs`): a test must prove it.

## Sources

- VIPs: https://slack.com/help/articles/34963579361683-Add-contacts-as-VIPs . Preferences, "VIP": search
  and select people, "Remove". Switch "Always allow notifications from VIPs": delivered during Do Not
  Disturb; its default is not stated. DMs and mentions from VIPs show in "VIP unreads" at the top of the
  sidebar. Activity, "Filters", "VIP". At most 300 people and apps. No marker icon, no profile or row
  menu entry described.
- Our references: user pref `vip_users` (csv). Its write is unconfirmed. The switch's pref is unknown.
- Emoji: https://slack.com/help/articles/206870177-Add-custom-emoji-and-aliases-to-your-workspace .
  "Add Emoji", "Upload Image", "Give it a name", "Save". JPG, PNG or GIF, "Square images under 128KB and
  with transparent backgrounds work best", a GIF has at most 50 frames. Alias: "Add Alias", "Choose
  Emoji", "Enter an alias".
- `admin.emoji.add` is Enterprise admins only and takes a URL: not our call. No upload call is documented.
- Event https://docs.slack.dev/reference/events/emoji_changed/ : `subtype` `add` {name, value}, `remove`
  {names[]}, `rename` {old_name, new_name, value}; absent or unknown: read `emoji.list` again.

## Scope

In: tasks 1 to 6. Out: removing an emoji (no documented call, `emoji.list` does not say whose it is),
emoji packs, VIP sound, workflows as VIPs, a marker icon beside names (undocumented).

## Defaults

- D1 `VIP_WRITES_AVAILABLE = false`: on a real account the list is read from `vip_users` and works
  everywhere (section, Activity, notifications), but the controls to change it are absent. Preferences
  shows the list and "Add or remove VIPs in Slack. Changes show up here." No local copy: two
  different lists would confuse. The demo has all controls.
- D2 The switch is on by default and kept on this computer: it only decides what this app shows.
- D3 During a pause or the schedule a VIP's message notifies when it would without the pause AND it is a
  direct or group message, or mentions you (as `mentions_you` counts). Keywords and the
  Everything level alone do not break through. Mutes, temporary mutes and Nothing still win: VIP
  lifts only the pause.
- D4 "VIP unreads": first section, only while it has rows. Rows: an unread DM with a VIP; any other
  conversation holding an unread direct mention or group DM message from a VIP that the app saw
  arrive (the counts do not say who wrote, so after a restart only DMs). Muted conversations stay out.
  The row is there instead of in its own section. A row just read stays while the pointer is over the
  sidebar, as rows with a filter do. The section can fold, not move, rename, sort or take drops; a
  row's menu acts on its real section.
- D5 Activity's "VIP" check sits in the filter menu of the All tab and shows only what VIPs wrote or did;
  saved per workspace on this computer like the other kinds.
- D6 `EMOJI_ADD_AVAILABLE = false`: no "Add emoji" on real accounts. The real client refuses the call
  without sending anything (no guessed request in the code). The demo has it all.
- D7 Name: lower case letters (any script), digits, `_`, `-`; up to 100 characters; surrounding colons and
  spaces dropped; capitals are lowered while typing. Taken when a custom or standard emoji has it.
- D8 Picture: PNG, JPG, GIF by content, at most 128 KB, a GIF at most 50 frames; larger is refused in the dialog.
- D9 Alias in the same dialog behind a choice "Upload image" / "Add alias".
- D10 On a write that Slack refuses the old state returns with a toast that says why.

## Tasks

### [x] 1. One guard for changes a slower read would undo. Model: opus

Files: new `core/src/model/local_changes.rs` (or similar), `core/src/model/{mod,unread}.rs`,
`core/src/sync/{full,mute,notify,dnd,share,sections}.rs`, `core/src/notify_prefs/mod.rs`, tests under `core/tests/sync/`.

Generalise `keep_membership`: a register per change key (membership of a channel, mute of a channel, level and
temporary mute of a channel, global level, keywords, mute sounds, schedule, snooze, sidebar sort).
A change is pending until Slack answers, then "taken" at a new generation. A read notes the
generation before its request; when it is applied, every key that is pending or newer than that keeps the local value,
all others take the read. Every read goes through it: boot, `refresh_quick_reactions`, `reread`, `dnd.info`. It replaces
`mute_gen`, `notify_gen`, `sort_gen`, `member_gen` where it covers them; `keep_membership` moves onto it.
A refused write puts the old value back only when no newer change of the same key was made. A
`pref_change` event keeps pending keys (the read after our own write settles them).

Tests (core, held answers, conditions not times), each for "read answered before the write, applied after":
mute and unmute against boot and against the prefs read; level; keywords; schedule; pause and resume against
`dnd.info`; sort; star, unstar and section move (expected to pass already); an unrelated channel's mute in the same
answer is still taken; a refused first write does not undo a second; a change on another client after ours is taken.

Acceptance: each new test of a broken case fails on the old code (say which did), all core tests green.

### [x] 2. VIP rules in core

Files: new `core/src/vip.rs`, `notify.rs`, `realtime_messages.rs`, `notify_prefs/`, `view_sidebar.rs`, `activity.rs` and its view,
`settings.rs`, `sync/` (command, serve, notify or a new file), `demo/`, `slack-api/src/types/prefs.rs` (`vip_users`).

`VIP_WRITES_AVAILABLE`, `VIP_MAX = 300`; `Command::SetVip { user, vip }`; written as the whole csv with `users.prefs.set`, one
write at a time in order, through task 1's guard, refused by core when not available. View data: the VIP list as
ready rows (names, avatars; unknown people fetched), whether it can be changed, `vip` on profile views and DM rows,
`people` matches for the add field. Split `sync/command.rs` first (768 lines).

Tests: VIP DM and mention notify in a pause and in the schedule; not with the switch off, not when muted, temporarily muted or
at Nothing, not by keyword or Everything alone; a non VIP stays silent; csv parse (spaces, empties, doubles) and
write; add, remove, 301st refused; refused write restores; two quick changes end with both; event and boot take the account's
list; section holds unread VIP DMs, a seen mention, gives them back when read, each row once, real section
known to its menu; Activity filter; a real account's `SetVip` sends nothing.

### [x] 3. VIP in the app

Files: `ui/prefs.rs`, new `ui/prefs/vip.rs`, `ui/profile/{card,full}.rs`, `ui/section_menus.rs`, `ui/sidebar.rs`, `ui/views/activity.rs`, README, docs.

User goal: choose whose messages always reach me. Card and full profile: a "VIP" toggle button beside Message
(accessible label "Add to VIPs" / "Remove from VIPs", pressed look when on), never on yourself; without writes a VIP
gets a quiet "VIP" tag in its place. DM row menu: "Add to VIPs" / "Remove from VIPs". Preferences, "VIP" after
Notifications: the switch, a search field with matches to add, the list with "Remove", empty line "No VIPs yet".
States: empty, no match, long names, 300 reached, refused. Sidebar section "VIP unreads" with the existing section and row motion.
Shared parts: `clickable`, `modal::button`, `Menu`, `switch.rs`, existing list and avatar parts, `switcher.rs`.

Tests in existing files (`prefs.rs`, `profile.rs`, `section_menus.rs`): add and remove from each place in the demo; no control without
writes. Snaps, light and dark: pane, card, full profile, sidebar with the section.

### [ ] 4. Custom emoji in core

Files: `custom_emoji.rs`, new `core/src/emoji_add.rs`, `realtime.rs` (event), `sync/` (new file), `source.rs`, `source/{client,session}.rs`, `demo/`, `slack-api` event types.

`emoji_changed` on every account: add, remove (aliases of it too), rename, else read the list again; model and cache follow, token dropped from
URLs, a list read begun before an event does not undo it. Checks: `check_name(name, &CustomEmoji) -> Result<String, NameProblem>`,
`check_picture(&[u8]) -> Result<Picture, PictureProblem>` with ready wording. `Command::AddEmoji { name, what: Picture | Alias }`, checked again in
core; busy, done and refused as view data for the dialog; success updates the model at once. `EMOJI_ADD_AVAILABLE`.
Picture bytes only in memory, no names or contents in logs or Debug output.

Tests: name rules and clashes (custom, standard, standard alias); picture type by content, 128 KB edge, 50 and 51 frames, broken file;
add shows in picker, autocomplete and a message; alias to custom and standard; refused keeps the set and says why; each event subtype; unknown subtype reads again; the cache
after a restart; a real account sends nothing.

### [ ] 5. "Add emoji" dialog

Files: `ui/emoji_picker.rs` (footer), new `ui/emoji_add.rs`, `ui/form_modal.rs` if it fits, README, docs.

User goal: make a picture usable as :name:. Picker footer: "Add emoji" at the right, absent when not available. The dialog:
choice of image or alias; "Upload image" opens the system file dialog; preview on light and dark; "Give it a name" with
colons drawn; problems shown under the field while typing; "Save" off until all is right, busy while sending; on success it closes with a toast and
the emoji is in the picker. Alias: "Choose emoji" opens the picker as the status dialog does. Escape and focus as other
dialogs. Tests in `custom_emoji.rs` or `emoji_choices.rs`: add and use in the demo, clash, too large, alias, refused keeps the input, absent on real accounts.
Snaps, light and dark: footer, empty dialog, filled, error, alias.

### [ ] 6. Close

Docs: decisions, review-later, live-testing (what a probe must record: the web client's requests and answers when a VIP is added and
removed, the switch's pref and default, whether channel messages break through, the event after it; the request, answer and errors of adding
an emoji and an alias and the real limits), references. README features. Delete this file. Land.

## Decide yourself

Sizes and spacing from neighbouring parts, key names, private helper names. Look: Slack's own.

## Log

### Plan review (these win over the text above)

Task 1
- P1 `dnd.info` begun before the click is already guarded (`sync/dnd.rs`), as is boot begun before a mute, level or sort. The gap: a
  read begun after the click, answered before Slack takes the write. Test both orders per key; some pass on the old code. Say which failed.
- P2 Events and applied reads also advance a key's generation (as `take_notify_prefs` does now), so an older boot cannot undo them.
  `all_notifications_prefs` arrives whole: a whole-pref stamp.
- P3 Keep Slack's last known value per key, updated by events and reads also while a write is pending; a refusal restores that, not a value
  Slack never had (as `Held` in `sync/section_queue.rs`).
- P4 Writes of the same key go out one after the other; the last wins.
- P5 `snooze_gen`, `dnd_events`, `link_gen` and pause ownership stay; add only "pending", which also covers a `DndUpdated` event.
- P6 Sections and stars keep `Reread` and the queue. Tests only, fix only if one fails.
- P7 More files: `realtime.rs` (`on_pref`, `DndUpdated`), `realtime_sections.rs`. Tests live in `core/tests/{dnd,notify_prefs,sections}.rs`,
  `section_writes/`, `sync/`; near 800 lines, put new ones in a module of `tests/sync/`.

VIP
- P8 A conversation's own Nothing is read as Mentions in this app: only a global Nothing silences VIPs.
- P9 The app tells core while the sidebar is held; core keeps a read row in "VIP unreads" until release. The open conversation stays there until another
  opens. So no row moves under the pointer and Option+Shift+Down skips none.
- P10 The section does not fold and its header has no menu (an unfoldable list of unread rows needs neither). It is inserted after the local sort, stays out of
  `step`, `can_move_*`, `full_order`, header drag and drop anchors; ignores the sidebar filter; newest activity first.
- P11 A row carries its real section's id and kind; row menu, drag, bulk manage and `starred` use that. Whether a section is empty is decided before rows are lifted
  out.
- P12 Seen mentions: author and ts kept per conversation in memory, VIP decided when drawn, cleared by read or delete. Thread-only replies do not count.
- P13 `vip_users` is cached as mutes are, for an offline start. Read leniently; "Changes show up here" is on the probe list. The switch is per workspace.
- P14 Activity: a separate `vip_only` flag, off by default, by the item's actor, with its own empty text.

Emoji
- P15 `SlackSource::emoji_add(name, Picture | Alias) -> Result<EmojiValue>`, default refused; the real client keeps the default.
- P16 The demo's emoji list becomes stateful, picture bytes served through the uploads map `media_bytes` checks first, a new URL per add.
- P17 "Memory only" is about the unsent picture (preview through the local key path); a sent emoji is cached like any other.
- P18 Unknown events and reconnects read the list again through a `Reread`; a crossed read is dropped and repeated.
- P19 JPG: header check only, no new dependency. PNG and GIF with the crates core has.
