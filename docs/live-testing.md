# Live testing with slack-live

`slack-live` is the only way agents use Casper's real Slack session. It reads the session from
the Keychain as the app does, keeps the token and cookie in memory only, and enforces its rules
itself: callers cannot turn redaction off or write outside the self-DM. It supersedes the old
`slack-probe` (its shape output is `--shape`).

Casper's terms: "Read + self-DM". The one exception is a button press, which only Casper can
confirm (see "The press").

## What it may do

- `call <method> [params]`: read methods on the allowlist only (`slack-live methods` prints it).
  Anything else is refused before any request. Never `users.list`. `stars.list` takes only
  `count`, `page`, `limit` and `cursor`.
- `self <method> [params]`: writes (post, update, delete, schedule, reactions, pins, mark, saved,
  `files.upload`) and a few reads, only in the self-DM. Each method takes only the parameters on
  its own list (`slack-live methods` prints them); `file`, `file_comment`, `attachments`,
  `link_names` and `parse` are on none. The tool finds the self-DM at runtime (`auth.test`, then
  `conversations.open` with the user's own id). Every channel parameter (`channel`, `channel_id`,
  `item_id`) must be the self-DM, one must be given, and no parameter may mention another
  conversation, file or workspace id. Posted `text`, `initial_comment` and `title` start with
  `[rusty-slack test]`, `blocks` always get a prefix line first, file names start with
  `rusty-slack-test-`.
- Casper keeps notes in his self-DM, so any request on an existing message first fetches that
  message (from the history, or its thread for a reply) and is refused unless its text starts
  with `[rusty-slack test]`: edits, deletes, attachments, pins, reactions, saved items,
  `conversations.mark` (`ts`), `subscriptions.thread.mark` (`thread_ts`), and a reply
  (`thread_ts` on `chat.postMessage`, `chat.scheduleMessage`, `files.upload`).
  `chat.deleteScheduledMessage` deletes only a scheduled message with the prefix.
- `self drafts.*`: a scheduled message in the self-DM (#70), nothing else. `destinations` must be
  exactly `[{"channel_id": "self"}]`: no thread, no second entry, no other key. `text` and
  `date_scheduled` (unix seconds) are required and the text gets the prefix. `drafts.list` takes
  no parameters and returns only the tool's own live drafts, with a count of the others. Update
  and delete work only on a draft in that list. The tool fills in the draft's version. Pass
  `"client_last_updated_ts": "now"` only after a `draft_has_conflict`.
- `gateway --seconds N [--self-only]`: connects to the realtime gateway, sends only pings, and
  records event counts by type and up to 200 redacted events. `--self-only` keeps self-DM events.
  `N` is at most 150 and the handshake counts against it. `--steps <steps>` also runs `self`
  steps, as `run` takes them, from the first event on: same guards, same pace. No `call` steps
  and no `drafts.*`. No step starts in the last 5 seconds. A step still waiting at the end gives
  `"error": "recording_ended"` and may have landed. When the handshake failed or no event came,
  no step ran: step 0 gives `"error": "not_started"` and nothing was sent. `--self-only` can hide
  `saved_*` and `star_*` events, whose channel sits elsewhere: leave it off for those.
- `press <target>`: one button press, below.
- `media <ts>`: the files of one self-DM message, see "The media check".
- `edge-pictures <letter>`: does the people search behind `@` send pictures? See "The picture check".
- `run [steps]`: up to 50 steps in one process, so later steps can use values from earlier replies
  without the caller seeing them.

JSON input that gives a key twice is refused.

## The press

`press '{"channel": "C...", "ts": "...", "button": N}'` sends one `blocks.actions`, the call the
web client makes for a button. It can change something in another system, so:

- Casper picks the message and the button. An agent never does, and never runs this command.
- It takes those three parameters only, as plain values. `button` counts the buttons in the
  message's own blocks from the top, from 1. Menus, link buttons and attachment buttons are refused.
- Casper confirms in the macOS dialog: Touch ID, Apple Watch or his login password
  (LocalAuthentication, `deviceOwnerAuthentication`). No flag, variable, stdin or terminal can
  answer it, and an earlier authentication does not count. It closes after 60 seconds. A cancel, an
  error or no answer refuses and sends nothing. Without support for it, as on any other platform,
  the press is refused before the Keychain is read.
- The dialog shows the button's number, the number of buttons and its style. Never the label or the
  value, so he checks the message in Slack first. Slack's own "are you sure" for a button is not
  shown.
- One press per process, never retried, not even after a rate limit. After any error but
  `refused`, look in Slack before anything else: the press may have landed.
- A dialog Casper did not start himself: he cancels it.

## The picture check

`"$live" edge-pictures a` sends the app's own edge `users/search` (same request, 25 people) for one
letter, then `users.info` for the signed-in user, and prints counts only. It is the only edge call
the tool makes. It takes four calls of the budget (`auth.test` and `client.userBoot` come first).

- `with_image_*` and `with_avatar_hash` count non-empty fields in `profile`.
- `no_avatar` counts the people who are not deleted and have neither `image_72` nor `image_48`: the
  app stores them without an avatar, over any it had. `no_avatar_with_hash` counts those of them
  with an `avatar_hash`: Slack has a hash but sent no URL. That does not prove a picture exists.
- `refused_image_*` counts the URLs the app would never request (its media host rule in
  `slack-api`). `image_72`, then `image_48`, is the avatar in lists; `image_192` is the profile. The
  tool does not download pictures.

| Outcome | Proves | Does not prove |
|---|---|---|
| Search: every `with_image_*` 0, `users` above 0. `users_info_me`: `with_image_72` 1 | This search sent no URLs, so in the app it erases the stored avatars of the people it finds | That it is the only cause |
| Search: `with_image_72` equals `users` | This search erases no avatar: look for another cause | That another search or another call erases none |
| Search: some `with_image_*` between 0 and `users` | Nothing on its own: inconclusive. Each person in `no_avatar` loses a stored avatar, if the app had one | That those people have no picture |
| `refused_image_*` above 0 | Those URLs cannot load in the app, whatever is stored | That the other URLs load |
| Every `refused_image_*` 0, some `with_image_*` above 0 | The first URL of each picture passes the host rule | That it loads: a redirect to a refused host or a failed download does not show here |

- `users` at 0 says nothing: try another letter. Every `with_image_*` at 0 in `users_info_me`
  too: there is nothing to compare with.
- A failure is a code (`http_status_403`, `not_allowed`). A failed `users.info` shows its code in
  `users_info_me` and keeps the search counts.

## The media check

`"$live" media 1700000001.000100` reads the self-DM message with that `ts` and, for its first 4
files, fetches `url_private`, `url_private_download`, `mp4`, `mp4_low`, `aac`, `hls`, `vtt` and
`thumb_video` with the `d` cookie alone (no token), as the app's media client does: only Slack's
media hosts get the cookie. A playlist is followed two levels (variant, then init or first segment).
It reads only, up to 25 MB a fetch, each fetch paced and counted like a call.

It prints, per file, `mimetype`, `filetype`, `subtype`, `mode`, `media_display_type`, `duration_ms`,
the number of waveform samples, the transcription status and whether it has a preview, and per fetch
`ok` or an error code, `slack_host`, the content type, the size, and the container, brand and codecs
read from the bytes. No URL, name, transcript or byte of a file. `html` as container means Slack sent
a page (the sign-in page) instead of the file.

## Output

JSON on stdout. Exit 0 ok, 1 Slack or transport error (`{"ok": false, "error": "<code>"}`),
2 refused (`{"ok": false, "refused": "<reason>"}`).

Replies are redacted, always:

- every string becomes `str(<length>)`,
- Slack ids become `id(<hash>)`, stable across runs of one install, so identity can be compared,
- message timestamps become `ts(#<rank>)`, their order within the reply,
- integers below one million stay (counts), other numbers become `num`,
- field names, bools, nulls, `ok`, error codes and short enum values of `type`, `subtype`,
  `error`, `warning`, `presence` and similar stay,
- keys of map-like objects (emoji names, channel ids as keys) become `key(<hash>)`,
- arrays longer than `--items N` (default 20) end with `more(<n>)`.

In `self` mode (and `gateway --self-only`) timestamps stay plain and a `text` that starts with
`[rusty-slack test]` shows. Nothing else changes.

`--shape` prints one line per key path with types, array lengths and bool counts instead.

## Usage

The binary lives at `~/Library/Application Support/rusty-slack/bin/slack-live`. Params and steps
are JSON, as an argument or on stdin (`-`).

```sh
live="$HOME/Library/Application Support/rusty-slack/bin/slack-live"
"$live" call auth.test
"$live" --shape call client.userBoot
"$live" call conversations.history '{"channel": "self", "limit": 5}'
"$live" self chat.postMessage '{"channel": "self", "text": "hello"}'
echo '[{"self": "chat.postMessage", "params": {"channel": "self", "text": "react here"}},
       {"self": "reactions.add", "params": {"channel": "self", "name": "eyes", "timestamp": "$0/ts"}}]' \
  | "$live" run -
"$live" gateway --seconds 60 --self-only
echo '[{"call": "client.userBoot"},
       {"call": "conversations.history", "params": {"channel": "$0/channels/0/id", "limit": 1}}]' \
  | "$live" run -
```

Placeholders: `"self"` in a channel parameter is the self-DM, `"me"` in `user` or `users` is the
signed-in user. `"$N/json/pointer"` takes a value from step N's raw reply (memory only). A
`self` step may use a reference only in an id or timestamp parameter (`ts`, `thread_ts`,
`timestamp`, `latest`, ...) and only to an earlier `self` step, so no read content or read id
reaches the self-DM.

`--team N` picks the workspace by its position in `sessions.json` (default 0, the first). Signing out
and in again moves a workspace to the end.

## Rate limits

Every slack-live process shares one state in `~/Library/Application Support/rusty-slack/slack-live/`
(`pace.lock`, `pace.json`), so parallel agents queue behind each other:

- at most about three calls a second over all processes, each attempt (retries included) counted
  against a budget of 500 calls per UTC day (`"error": "daily_budget_spent"`),
- a process holds the pace lock from its admission through the send and the response, so the
  next process sends at least one gap later. Waiting for the lock is bounded by the run's
  deadline (`"error": "run_deadline"`),
- a rate limit is recorded at once, and every process refuses calls until its `Retry-After` has
  passed (`"error": "rate_limited_until"`). A recorded limit lies at most 60 seconds ahead,
  whatever `Retry-After` said,
- a `Retry-After` of at most 10 seconds is waited out and the call retried once (uploads too);
  a longer one, or a longer limit another process recorded meanwhile, fails at once
  (`"error": "ratelimited"`, with `retry_after_s`).

Every run ends within an agent's three minutes. 150 seconds after start, `run` starts no more
steps (`{"ok": false, "error": "run_deadline", "step": i}`) and no retry wait may cross that
time. A gateway recording lasts at most 150 seconds with its handshake, shortened so it ends 5
seconds before the backstop. At 170 seconds a watchdog thread stops the process hard and prints
`{"ok": false, "error": "backstop_timeout", "steps": [...]}` with every step that finished.

## Files are off limits

Agents never read or copy files in the app's data directory
(`~/Library/Application Support/rusty-slack`: the SQLite caches, `sessions.json`, the media cache,
`slack-live/`) apart from running the installed `bin/slack-live`. Reading them skips redaction.
Tests use temp directories, never the real cache.

## The Keychain prompt and rebuilds

macOS ties "Always Allow" to the exact binary. So the tool is built once and installed at the fixed
path above by `scripts/install-live-tool`; agents never rebuild it casually and never run it from
`target/`. After an install that changed the binary, the first run that reads the session shows
one Keychain prompt, and Casper clicks Always Allow. Each other workspace (`--team N`) prompts once
too, when first used. Installing an unchanged binary changes nothing.

The install signs the binary with the hardened runtime and no entitlements
(`scripts/sign-live-tool`), so macOS ignores `DYLD_INSERT_LIBRARIES` and refuses debuggers: code
cannot be injected into this binary. It installs nothing when that check fails, and prints the
binary's cdhash, the hash macOS knows it by.

What the signing does not cover:

- An approval of an ad-hoc signed binary is tied to its cdhash, and a new install does not withdraw
  older ones. An older approved build (or `slack-probe`), unhardened, could still read the session without a prompt,
  until its entry is removed (step 1 of the sitting).
- The rusty-slack app uses the same Keychain item, and its local builds are unhardened.
- The installed path is writable by the same user, so the binary can be swapped. Only a new Keychain
  prompt gives that away.

Rebuild only when the tool itself must change (a new allowlisted method, a redaction fix). New
tests need no rebuild: they are new `call`, `self` or `run` invocations.

The whole request (method and parameter allowlists, channel guard, blocks, references) is checked
with placeholder ids before the session is read, and so are the shared rate limits. Refused
requests, `help` and `methods` never read the Keychain and never call Slack.

## The sitting with Casper

One rebuild, one Keychain prompt and one sitting for everything that waits on a real account. About
43 minutes. Several payloads are unconfirmed (docs/reference/drafts-and-actions.md).

| # | Who | Min | What | Proves |
|---|---|---|---|---|
| 1 | Casper | 1 | Remove old Keychain approvals | no older build can read the session |
| 2 | Agent, Casper's password | 2 | Install and approve `slack-live` | the tool reads this Mac's session |
| 3 | Agent | 2 | `stars.list`, picture check | the stars shape; do search results carry avatars |
| 4 | Agent | 2 | History with `oldest` | jump to "Beginning" and to a day gets the right page |
| 5 | Casper | 4 | Send a GIF, record a video and a voice clip | material for 6 and 7 |
| 6 | Agent | 1 | Shape of the GIF | what Slack's picker posts |
| 7 | Agent | 4 | Clips: fields, container, codec, cookie | #105 |
| 8 | Agent, Casper looks | 2 | Create, move, delete a scheduled draft | `drafts.*` works (#70) |
| 9 | Agent, Casper looks | 1 | Schedule one that arrives | `drafts.create` really sends (#70) |
| 10 | Casper | 2 | Star events | #29 |
| 11 | Agent | 2 | Saved events and own writes | #29, #72, #12 |
| 12 | Agent | 1 | Did it arrive | #70 |
| 13 | Casper types, agent | 4 | Errors of `drafts.list` and `drafts.create` | #70, #104 |
| 14 | Agent | 4 | Writes never tried: upload, pin, hide a preview | the upload flow, pin items, `chat.deleteAttachment` |
| 15 | Agent | 3 | Reads never tried | file search, permissions, bookmarks, `messages.list` |
| 16 | Casper looks | 1 | Emoji in an attachment title | #115, by eye only |
| 17 | Casper | 4 | One button press | #103, the message form of `blocks.actions` |
| 18 | Casper and agent | 3 | Delete the leftovers | a clean self-DM |

Casper is needed at 1, 2, 5, 8, 9, 10, 13, 16, 17 and 18. His commands (10 and 17) run in his own
Terminal window, because the agent cannot talk to him while a command of its own runs. Their output is
redacted and goes to files in `/tmp`, which the agent reads once he says it is done.

**Casper has ready:** rusty-slack signed in, the official Slack desktop app, a Terminal window, a camera
and microphone allowed for Slack, at least one starred conversation, **no unsent draft in his self-DM**,
and the link of one app message in a real channel with a button that is harmless to press (ideally in a
channel that has bookmarks). Every step uses the first workspace in the app's stored list. He has one,
so that is the one. Step 2 checks it.

A link `.../archives/C0123ABCD/p1700000001000100` is channel `C0123ABCD` and ts `1700000001.000100`: a
dot before the last six digits, and nothing from a `?` on. Below, `C0123ABCD` and `1700000001.000100`
stand for that message.

**The agent's part.** For the session Casper talks to, not a subagent. Read all steps first. "Ask"
means: send the message and end the turn. "Stop" means: the sitting is over, tell him why. Run every
command from the root of the checkout, with a timeout of 180 seconds, and set `live` in it as under
Usage, because the shell forgets it between calls. `<ts>` is a value read from the previous output.

**Before he sits down** (agent, 5 min, not in the total):

- [ ] The checkout is the one named to you as reviewed. `tools/slack-live/src/media.rs` and
      `scripts/sign-live-tool` exist there and `git status` shows no changed code. If not, stop.
- [ ] No other agent runs `slack-live` until the sitting is over.
- [ ] Build, so step 2 takes seconds, and note the cdhash the installed tool will have. This installs
      nothing:

      ```sh
      export PATH="$HOME/.cargo/bin:$PATH"
      cargo build --release -p slack-live
      cp target/release/slack-live /tmp/slack-live-check
      scripts/sign-live-tool /tmp/slack-live-check
      scripts/sign-live-tool --check /tmp/slack-live-check
      rm -f /tmp/slack-live-check
      ```

- [ ] Then ask whether he has everything under "Casper has ready", and for the name of his workspace.

**Calls and time.** Without reruns about 150 of the day's 500 calls, media fetches included. Other runs
of the same UTC day count too.

**When a step fails**, unless the step says otherwise: note the error code and go on with the next
step. `rate_limited_until` or `ratelimited`: wait a minute and rerun. `daily_budget_spent`: stop, and
go on after 00:00 UTC. Never rebuild during the sitting.

**A second Keychain prompt.** One is expected, at the first `auth.test` of step 2 (or its rerun, when
nobody answered or he denied it by mistake). At any later one Casper clicks **Deny** and says so. The
agent runs nothing else on the session. It asks which button he clicked at the first prompt, runs
`scripts/sign-live-tool --check "$live"` and compares the `cdhash:` line with the one noted in step 2.

- He clicked **Allow**, the check passes and the cdhash is the same: not a swap. Allow covers one read
  only, so the next run had to ask again. Run `"$live" call auth.test` again, he clicks **Always Allow**,
  and once more: no prompt. Then go on. This second try happens once.
- The check fails or the cdhash differs: this is not the binary that was installed. Stop, whatever he
  clicked, and give him both hashes.
- The cdhash is the same but he clicked **Always Allow**, is not sure, or the second try prompts again:
  unexplained. Stop, and tell him so.

### 1. Remove the old approvals (Casper, 1 min)

- Press Cmd-Space, type `Keychain Access`, press Return. If macOS offers the Passwords app instead,
  click **Open Keychain Access**.
- Click **login** under Default Keychains, then **All Items**, and type `rusty-slack` in the search
  field.
- Double-click the item named `rusty-slack` whose Account is the workspace's id (starts with `T`).
  Leave its password hidden.
- Click the **Access Control** tab. Under **Always allow access by these applications:** select a
  `slack-live` or `slack-probe` entry (the older tool it replaced) and click **-**. Repeat until
  neither is left. Leave every other entry: the app's own, such as `rusty-slack`, stay.
- Click **Save Changes**, type the login password if asked, and close the window.
- Neither is there (likely on a new Mac): nothing to remove. He cannot find the item, or macOS refuses:
  the agent notes that older builds may still be approved, and goes on.

### 2. Install and approve (agent, 2 min)

Casper sits at the Mac before this starts.

```sh
PATH="$HOME/.cargo/bin:$PATH" scripts/install-live-tool
"$live" methods
"$live" call auth.test
```

- Expect: `installed: ...` and `cdhash: ...`, the same cdhash as noted before he sat down. Another one:
  stop, before anything reads the session.
- `unchanged: ...` means this build was installed before. If step 1 did not remove its approval, there
  is no prompt.
- `not installed: ...` or a build error: any old tool is still in place. Stop, the sitting is off.
- `methods` must list `stars.list`, `media` and `press`. If not, stop.
- Casper: a Keychain prompt names `slack-live`. He types his login password and clicks **Always
  Allow**, not Allow.
- Expect: `"ok": true`. Run `auth.test` once more: `"ok": true` again, without a prompt. If it prompts:
  "A second Keychain prompt", above.
- The right workspace: `team` is `str(<n>)`, and `n` must be the number of characters in the name of
  Casper's workspace. If it differs, stop.
- `backstop_timeout`: nobody answered within 170 seconds. Rerun. `keychain_read_failed`: he denied the
  first prompt. Rerun if that was a mistake, else stop.

### 3. Stars and pictures (agent, 2 min)

```sh
"$live" call stars.list '{"page": 1, "count": 100}'
"$live" edge-pictures a
```

- Expect: `items[]` with `type` and `channel`, and `paging`. Then counts only, for the letter `a` only.
  Note them. What they mean: "The picture check".

### 4. History with `oldest` (agent, 2 min)

The app's jump to "Beginning" asks with `oldest=0.000001` and expects the first messages
(`crates/core/src/day_chip.rs`).

```sh
"$live" self conversations.history '{"channel": "self", "limit": 5}'
"$live" self conversations.history '{"channel": "self", "limit": 5, "oldest": "0.000001", "inclusive": true}'
"$live" self conversations.history '{"channel": "self", "limit": 5, "latest": "0.000001", "inclusive": true}'
```

Then halfway between the oldest `ts` of the second reply (`a`) and the newest of the first (`b`):

```sh
mid=$(python3 -c 'a, b = <a>, <b>; print(f"{(a + b) / 2:.6f}")')
"$live" self conversations.history '{"channel": "self", "limit": 5, "oldest": "'$mid'", "inclusive": true}'
"$live" self conversations.history '{"channel": "self", "limit": 5, "latest": "'$mid'", "inclusive": true}'
```

- Note for each: whether the page is the oldest or the newest of its range, its order, `has_more`, and
  whether `response_metadata.next_cursor` is there. Wanted: with `oldest` alone, the 5 messages right
  after it. The third reply should be empty.
- Fewer than 6 messages in the self-DM cannot tell the two apart: post six first
  (`self chat.postMessage`, text `filler`), and delete them in step 18.

### 5. A GIF and two clips (Casper, 4 min)

In the self-DM, in the official desktop app, in this order:

1. The GIF button (or `/giphy`, Slack's own picker), pick any GIF, send.
2. The video clip button: record about 5 seconds, speaking one short sentence, and send.
3. The audio clip button: the same.

He says when all three are sent. Nothing private in picture or sound.

### 6. The GIF's shape (agent, 1 min)

```sh
"$live" self conversations.history '{"channel": "self", "limit": 3}'
"$live" --shape self conversations.history '{"channel": "self", "limit": 3}'
```

- Note the three `ts` (oldest is the GIF). For the GIF: `subtype`, `bot_id` or `app_id`, whether it has
  `blocks` (which `type`s), `attachments` or `files`, and the size fields. A `<key>` in the shape means
  an object whose field names are hidden: note where.
- The app uses `/giphy` through `chat.command`. A picker GIF that looks different is a finding.

### 7. The clips (agent, 4 min)

At least a minute after they were sent, so the transcript is ready. With the `ts` of the two clips:

```sh
"$live" --items 40 self conversations.history '{"channel": "self", "limit": 2}'
"$live" --shape self conversations.history '{"channel": "self", "limit": 2}'
"$live" media <video ts>
"$live" media <voice ts>
```

- Note per clip: which of `mp4`, `aac`, `hls`, `vtt`, `audio_wave_samples`, `duration_ms` and
  `transcription` come back; each fetch's container and codecs; whether it is `ok` with a content type
  that is not `html`. That answers whether the `d` cookie alone fetches them.
- `transcription` is `processing`: rerun `media` once, a minute later.
- `not_allowed` with `slack_host: false`: the file sits on a host the app will not ask. A finding.
- `too_large`: the clip is over 25 MB. He records a shorter one.

### 8. Schedule, move and delete a draft (#70, agent, 2 min)

```sh
at=$(( $(date +%s) + 86400 ))
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}},
  {"self": "drafts.list"},
  {"self": "drafts.update", "params": {"draft_id": "$0/draft/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$(( at + 3600 ))'}},
  {"self": "drafts.delete", "params": {"draft_id": "$0/draft/id"}},
  {"self": "drafts.list"}]'
```

- Expect: one draft in the first list, none in the last. Note `other_drafts_hidden` and `has_more`.
- **The delete block**, used by this and later steps, once per draft that its list shows:

  ```sh
  "$live" run '[
    {"self": "drafts.list"},
    {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id"}}]'
  ```

- Step 0 fails with `attached_draft_exists`: the self-DM already has a draft. Run the delete block, then
  rerun. If its list shows no `drafts`, the draft is Casper's own: he clears it.
- Step 0 fails with `http_error`, `http_status_N`, `stalled`, `reply_not_json`, `internal_error`,
  `fatal_error` or `backstop_timeout`: the draft may have been created. Run the delete block and skip
  step 9.
- Step 0 fails with another error: nothing is scheduled. Skip step 9.
- `draft_has_conflict`: the draft is still scheduled. Run this, which takes the id from the list:

  ```sh
  at=$(( $(date +%s) + 90000 ))
  "$live" run '[
    {"self": "drafts.list"},
    {"self": "drafts.update", "params": {"draft_id": "$0/drafts/0/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$at', "client_last_updated_ts": "now"}},
    {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id", "client_last_updated_ts": "now"}},
    {"self": "drafts.list"}]'
  ```

- Any other error after step 0: the draft may still be scheduled. Run the delete block.
- Casper, before step 9: Drafts & sent in Slack shows no `[rusty-slack test]` item. If it does, he
  deletes it there, else it is sent to his self-DM a day later.

### 9. Schedule one that arrives (#70, agent, 1 min)

It is due in 5 minutes, around the end of step 11.

```sh
at=$(( $(date +%s) + 300 ))
date -r $at +%H:%M:%S
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}}]'
```

- Expect: `"ok": true`. The agent tells Casper the printed time, gives him the block of step 10 and ends
  its turn.
- `http_error`, `http_status_N`, `stalled`, `reply_not_json`, `internal_error`, `fatal_error` or
  `backstop_timeout`: it may have been created. Run the delete block and skip step 12.
- Another error: nothing is scheduled. Skip step 12.
- Casper: looks whether it shows under Scheduled in Drafts & sent, and says so. He leaves it alone.

### 10. Star events (#29, Casper, 2 min)

The tool cannot star, so he does it during a recording.

```sh
"$HOME/Library/Application Support/rusty-slack/bin/slack-live" gateway --seconds 60 > /tmp/slack-live-stars.json
```

- Casper: pastes that in Terminal, waits 10 seconds, stars one conversation in Slack, waits a few
  seconds, and unstars it. After a minute the shell prompt is back: he tells the agent.
- Expect, in the file: `star_added` and `star_removed` in `counts`, and where the channel sits in
  `events`. `"ok": true` with neither: the gateway does not send them. Note that.
- `connect_failed` or `connect_timeout`: once more.

### 11. Saved events and own writes (#29, #72, agent, 2 min)

```sh
"$live" gateway --seconds 90 --steps '[
  {"self": "chat.postMessage", "params": {"channel": "self", "text": "events"}},
  {"self": "saved.add", "params": {"item_type": "message", "item_id": "self", "ts": "$0/ts"}},
  {"self": "saved.update", "params": {"item_type": "message", "item_id": "self", "ts": "$0/ts", "mark": "completed"}},
  {"self": "saved.delete", "params": {"item_type": "message", "item_id": "self", "ts": "$0/ts"}},
  {"self": "reactions.add", "params": {"channel": "self", "name": "eyes", "timestamp": "$0/ts"}},
  {"self": "reactions.remove", "params": {"channel": "self", "name": "eyes", "timestamp": "$0/ts"}},
  {"self": "chat.update", "params": {"channel": "self", "ts": "$0/ts", "text": "events edited"}},
  {"self": "conversations.mark", "params": {"channel": "self", "ts": "$0/ts"}},
  {"self": "chat.delete", "params": {"channel": "self", "ts": "$0/ts"}}]'
```

- Expect: every step `"ok": true`, and `saved_added`, `saved_updated`, `saved_deleted`,
  `reaction_added`, `reaction_removed`, `message/message_changed`, `message/message_deleted` and
  `im_marked` in `counts`. A missing one is a finding: note it.
- `not_started`: nothing was sent. Rerun as it is.
- A failed step stops the rest and leaves the post. Find its `ts` with
  `"$live" self conversations.history '{"channel": "self", "limit": 3}'`, then remove it. If `saved.add`
  had worked and `saved.delete` had not, run the first line too:

  ```sh
  "$live" self saved.delete '{"item_type": "message", "item_id": "self", "ts": "<ts>"}'
  "$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
  ```

  Rerun once without the failed step.
- `chat.delete` itself fails: Casper deletes the `[rusty-slack test]` message in Slack. No rerun.

### 12. Did it arrive (#70, agent, 1 min)

Not before the time from step 9: if it is early, the agent ends its turn and Casper says when it is past.

```sh
"$live" self conversations.history '{"channel": "self", "limit": 3}'
"$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
```

- Expect: a message `[rusty-slack test] scheduled`. Delete it with its `ts`. If `chat.delete` fails,
  Casper deletes it in Slack.
- Not there two minutes after the time: note that, and run the delete block of step 8.

### 13. Draft errors (#70, #104, Casper and agent, 4 min)

A baseline first:

```sh
"$live" self drafts.list
```

Ask Casper to type a word in the self-DM's message field in Slack, **not send it**, switch to another
conversation, and say so. Then:

```sh
"$live" self drafts.list
at=$(( $(date +%s) + 86400 ))
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "over a draft", "date_scheduled": '$at'}},
  {"self": "drafts.delete", "params": {"draft_id": "$0/draft/id"}}]'
```

- `other_drafts_hidden` one higher than the baseline: `drafts.list` includes unsent drafts, so it can
  sync them (#104). Not higher: it does not, or Slack had not sent it yet. Look again once.
- The create: note whether an unsent draft blocks a scheduled one (`attached_draft_exists`).

Ask him to delete his draft. Then two creates for one conversation, and one in the past:

```sh
at=$(( $(date +%s) + 86400 ))
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "first", "date_scheduled": '$at'}},
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "second", "date_scheduled": '$at'}}]'
```

Run the delete block of step 8 for what its list shows, then:

```sh
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "past", "date_scheduled": '$(( $(date +%s) - 600 ))'}},
  {"self": "drafts.delete", "params": {"draft_id": "$0/draft/id"}}]'
```

- Note both error codes. `internal_error`, `fatal_error`, `has_more: true` or `other_drafts_hidden`
  above the baseline now: Casper looks in Drafts & sent for a `[rusty-slack test]` item, and the delete
  block is run.
- The past one succeeded and the delete failed: it was sent. Delete the message as in step 12.

### 14. Writes never tried (agent, 4 min)

Upload, the app's own flow:

```sh
"$live" self files.upload '{"channel": "self", "content": "live test", "filename": "upload.txt"}'
"$live" --shape self conversations.history '{"channel": "self", "limit": 1}'
"$live" self conversations.history '{"channel": "self", "limit": 1}'
"$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
```

Pins, for the shape of `pins.list` items:

```sh
"$live" --shape run '[
  {"self": "chat.postMessage", "params": {"channel": "self", "text": "pin me"}},
  {"self": "pins.add", "params": {"channel": "self", "timestamp": "$0/ts"}},
  {"self": "pins.list", "params": {"channel": "self"}},
  {"self": "pins.remove", "params": {"channel": "self", "timestamp": "$0/ts"}},
  {"self": "chat.delete", "params": {"channel": "self", "ts": "$0/ts"}}]'
```

Hiding a link preview:

```sh
"$live" self chat.postMessage '{"channel": "self", "text": "https://slack.com/about", "unfurl_links": true}'
"$live" self conversations.history '{"channel": "self", "limit": 1}'
"$live" self chat.deleteAttachment '{"channel": "self", "ts": "<ts>", "attachment": 1}'
"$live" self conversations.history '{"channel": "self", "limit": 1}'
"$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
```

- Expect: the upload's message has `files`; `attachments` on the link message, gone after
  `deleteAttachment`. No preview after a few seconds: note it and skip that call.

### 15. Reads never tried (agent, 3 min)

With the channel and `ts` of Casper's app message:

```sh
"$live" --shape call search.modules '{"module": "files", "query": "", "count": 5, "page": 1}'
"$live" --shape run '[
  {"call": "auth.test"},
  {"call": "permissions.info", "params": {"user_id": "$0/user_id", "channel_id": "C0123ABCD", "permissions": "[\"RENAME_CHANNEL\", \"ARCHIVE_CHANNEL\"]"}}]'
"$live" --shape call bookmarks.list '{"channel": "C0123ABCD", "channel_id": "C0123ABCD", "include_folders": true}'
"$live" --shape call messages.list '{"message_ids": "[{\"channel\": \"C0123ABCD\", \"timestamps\": [\"1700000001.000100\"]}]", "org_wide_aware": true}'
"$live" --shape call conversations.history '{"channel": "C0123ABCD", "latest": "1700000001.000100", "inclusive": true, "limit": 1}'
```

- Note the paging keys of the file search (inferred so far), the permission answer's fields, bookmark
  items (an empty list proves nothing), whether `messages.list` returns the message, and from the last
  reply whether the button sits in `messages[].blocks` or in `messages[].attachments[].blocks`.

### 16. Emoji in an attachment title (#115, Casper, 1 min)

The tool refuses `attachments`, so it cannot post this case (see "Not covered"). If Casper knows an app
message whose attachment title holds an emoji code, he opens it in the official client and says whether
the standard and the custom emoji draw as pictures. Otherwise skip: #115 stays open.

### 17. The one press (#103, Casper, 4 min)

Last, because it can change something outside Slack. The button must sit in the message's own blocks
(step 15). `button` counts from 1.

- Casper, in Terminal, with his own target filled in. It starts a recording, waits 10 seconds for it to
  connect, then asks for the press:

  ```sh
  live="$HOME/Library/Application Support/rusty-slack/bin/slack-live"
  "$live" gateway --seconds 120 > /tmp/slack-live-press-events.json &
  sleep 10
  "$live" press '{"channel": "C0123ABCD", "ts": "1700000001.000100", "button": 1}' | tee /tmp/slack-live-press.json
  wait
  ```

- The dialog comes up a few seconds later and stays for 60 seconds. He compares the button's number and
  style with the message in Slack, then approves with Touch ID or cancels. About two minutes after the
  start the shell prompt is back: he tells the agent, and says what changed in Slack.
- Expect: `"ok": true` in the press file, then `message/message_changed` or a `view_*` event in the
  events file.
- `"refused"`: nothing was sent. If he cancelled, or the message does not fit (its buttons sit in an
  attachment, for example), he may run it again with another message or skip it.
- `"error"`: it may have landed. Do not press again. Note the code and what he sees in Slack. Another
  try is his decision.

### 18. Clean up (Casper and agent, 3 min)

```sh
"$live" self conversations.history '{"channel": "self", "limit": 20}'
"$live" self drafts.list
```

- The agent deletes every `[rusty-slack test]` message still there (`self chat.delete`) and every draft
  in the list (delete block of step 8).
- Casper, by hand in Slack, because the tool never touches what it did not post:
  - in the self-DM: the GIF, the video clip, the voice clip, and his draft from step 13 if still there;
  - under Files: `rusty-slack-test-upload.txt`, the two clips, and the older
    `rusty-slack-test-a.txt` and `-b.txt` (#72);
  - Drafts & sent and Scheduled: no `[rusty-slack test]` item.
- Unstar or unpin anything left from steps 10 and 14.

### After it (agent)

Record in docs/reference/drafts-and-actions.md (and docs/reference/slack-web-api.md for the other
methods) what each step showed, with the date. Note the outcome on #12, #29, #70, #72, #103, #104, #105,
#110 and #115, tell Casper which rows of the table in "The picture check" the counts of step 3 match,
and delete the three files:
`rm -f /tmp/slack-live-stars.json /tmp/slack-live-press-events.json /tmp/slack-live-press.json`

### Not covered

The tool cannot do these, and this sitting does not prove them. Widening any of them is Casper's call.

- `attachments` on a post (#115), an unscheduled `drafts.create` and a read of a draft Casper typed
  (#104).
- A press of a button inside an attachment, or on an ephemeral message (#110): `press` sends the
  `message` container only.
- `client_msg_id` on `chat.postMessage`, `files.share` and deleting files (#72).
- Writes the app makes and the tool has no method for: `chat.command`, `chat.shareMessage`,
  `users.prefs.set` and `setNotifications`, `users.profile.set`, channel section, bookmark and
  conversation management (#69), and edge `users/list`.
