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

`--team N` picks the workspace by its position in `sessions.json` (default 0).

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
one Keychain prompt per workspace item, and Casper clicks Always Allow. Installing an unchanged
binary changes nothing.

Rebuild only when the tool itself must change (a new allowlisted method, a redaction fix). New
tests need no rebuild: they are new `call`, `self` or `run` invocations.

The whole request (method and parameter allowlists, channel guard, blocks, references) is checked
with placeholder ids before the session is read, and so are the shared rate limits. Refused
requests, `help` and `methods` never read the Keychain and never call Slack.

## The sitting with Casper

One rebuild and one Keychain prompt for everything that waits: `stars.list`, #29, #77, #72, #70
and one press. Needs this code reviewed and merged. The payloads are unconfirmed
(docs/reference/drafts-and-actions.md): record there what each step shows.

The agent runs steps 1 to 3 and 5 to 7 in its shell, with `live` set as under Usage in every command.
Casper runs 4 and 8 in his own Terminal window, because the agent cannot talk to him while a command
of its own runs. The agent gives him the block to paste and ends its turn. The redacted output goes
to a file in `/tmp`, which the agent reads once he says it is done, and then deletes.

1. **Rebuild and install.** `scripts/install-live-tool`
   - Look for: `installed: ...`, or `unchanged: ...` when this same build was installed before (step 2
     may then show no prompt). Either way `"$live" methods` must list `stars.list` and `press`. If it
     does not, the checkout is old: stop.
   - Casper: nothing yet.
2. **Keychain.** `"$live" call auth.test`
   - Look for: `"ok": true`.
   - Casper: click Always Allow, once per workspace. After that no step may prompt again.
3. **stars.list.** `"$live" call stars.list '{"page": 1, "count": 100}'`
   - Look for: `items[]` with `type` and `channel`, and `paging`.
   - Casper: have at least one starred conversation.
4. **Star events (#29, #77).** The tool cannot star, so Casper does it during the recording.
   - Casper: have the official Slack app open, then paste this in Terminal:

     ```sh
     "$HOME/Library/Application Support/rusty-slack/bin/slack-live" gateway --seconds 60 > /tmp/slack-live-stars.json
     ```

     Wait about 10 seconds, star one conversation in Slack, then unstar it. When the prompt is back,
     tell the agent.
   - Look for, in the file: `star_added` and `star_removed` in `counts`, and where the channel sits
     in `events`. With `"ok": true` and neither, the gateway does not send them: note that on #77.
5. **Saved events and own writes (#29, #72).** Casper: nothing.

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

   - Look for: every step `"ok": true`, and `saved_added`, `saved_updated`, `saved_deleted`,
     `reaction_added`, `reaction_removed`, `message/message_changed`, `message/message_deleted` and
     `im_marked` in `counts`. A failed step stops the rest: rerun without it, and delete the post
     (`self conversations.history`, then `self chat.delete`).
     `not_started` means nothing was sent: rerun as it is.
6. **Schedule, move and delete a draft (#70).**

   ```sh
   at=$(( $(date +%s) + 86400 ))
   "$live" run '[
     {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}},
     {"self": "drafts.list"},
     {"self": "drafts.update", "params": {"draft_id": "$0/draft/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$(( at + 3600 ))'}},
     {"self": "drafts.delete", "params": {"draft_id": "$0/draft/id"}},
     {"self": "drafts.list"}]'
   ```

   - Look for: one draft in the first list, none in the last.
   - `attached_draft_exists`: the self-DM already has a draft. It can be a test draft left by an
     earlier run: `"$live" self drafts.list` shows those in `drafts`, and only counts the others.
     Delete the first one with the block below, once per draft, then rerun. If `drafts` is empty it is
     Casper's own: he clears it, then rerun.

     ```sh
     "$live" run '[
       {"self": "drafts.list"},
       {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id"}}]'
     ```

   - `draft_has_conflict`: the draft is still scheduled. Rerun from the update on. The list is now step
     0, so the update and the delete both take the id from it:

     ```sh
     at=$(( $(date +%s) + 90000 ))
     "$live" run '[
       {"self": "drafts.list"},
       {"self": "drafts.update", "params": {"draft_id": "$0/drafts/0/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$at', "client_last_updated_ts": "now"}},
       {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id", "client_last_updated_ts": "now"}},
       {"self": "drafts.list"}]'
     ```

   - Casper: before the next step, check that Drafts & sent shows no `[rusty-slack test]` item, and
     delete one there if it does. Otherwise it is sent a day later, in his self-DM.
7. **A scheduled message arrives (#70).** Two turns, because the agent cannot wait that long.
   - First turn: schedule it, tell Casper the time it is due, and end the turn.

     ```sh
     at=$(( $(date +%s) + 420 ))
     "$live" run '[
       {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}}]'
     ```

   - Casper: look whether it shows under Scheduled in Slack. After the due time, say so and whether
     the message arrived.
   - Second turn, on his word: `"$live" self conversations.history '{"channel": "self", "limit": 3}'`
   - Look for: the message, text `[rusty-slack test] scheduled`. Then `self chat.delete` with its `ts`.
8. **The one press.** Casper picks an app message whose button is harmless to press, and copies its
   link. `.../archives/C0123ABCD/p1700000001000100` is channel `C0123ABCD` and ts
   `1700000001.000100` (a dot before the last six digits).
   - Casper, in Terminal, with his own target filled in. It starts a recording, waits 10 seconds for
     it to connect, then asks for the press:

     ```sh
     live="$HOME/Library/Application Support/rusty-slack/bin/slack-live"
     "$live" gateway --seconds 120 > /tmp/slack-live-press-events.json &
     sleep 10
     "$live" press '{"channel": "C0123ABCD", "ts": "1700000001.000100", "button": 1}' | tee /tmp/slack-live-press.json
     wait
     ```

     The dialog comes up a few seconds after that and stays for 60 seconds. He compares the button's
     number and style with the message in Slack, then approves or cancels. When the prompt is back,
     about two minutes after the start, he tells the agent and says what changed in Slack.
   - Look for: `"ok": true` in the press file, then `message/message_changed` or a `view_*` event in
     the events file.
   - On an error: do not press again. Note the code. Another try is Casper's decision.

Not in this rebuild, still open on #72: `client_msg_id` on `chat.postMessage`, the raw upload
methods, `files.share` and deleting files.
