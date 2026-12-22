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

One rebuild and one Keychain prompt for everything that waits: `stars.list`, #29, #77, #72, #70,
the picture check and one press. About 17 minutes. The payloads are unconfirmed
(docs/reference/drafts-and-actions.md).

Casper does step 1 in Keychain Access, and 7 and 10 in his own Terminal window, because the agent cannot
talk to him while a command of its own runs. The agent runs the other steps. The output of 7 and 10 is
redacted and goes to files in `/tmp`, which the agent reads once he says it is done.

**The agent's checklist.** For the session Casper talks to, not a subagent. The details of each step are
below: read them all first. "Ask" means: send the message and end the turn. "Stop" means: the sitting is
over, tell him why. Run every command from the root of the checkout, with a timeout of 180 seconds, and
set `live` in it as under Usage, because the shell forgets it between calls.

Before he sits down:

- [ ] The checkout is the one named to you as reviewed and built. `scripts/sign-live-tool` exists there
      and `git status` shows no changed code. If not, stop.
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

With him:

- [ ] Ask whether he has everything under "Casper has ready", and for the name of his workspace.
- [ ] Step 1: give him the clicks. Ask him to say when it is done.
- [ ] Step 2: install, compare the cdhash, run `methods`. Ask him to be ready for the prompt and to
      click **Always Allow**. Then run `auth.test` twice.
- [ ] Steps 3, 4 and 5: run them in a row, note the results. Ask whether Drafts & sent is clean.
- [ ] Step 6: run it. Give him the printed time, the look under Scheduled and the block of step 7. Ask
      him to say when both are done.
- [ ] Step 7: read the file. Step 8: run it.
- [ ] Step 9: when the time of step 6 has passed. Delete the message.
- [ ] Step 10: give him the block and how to fill it in. Ask him to say when it is done, then read both
      files.
- [ ] "After it", at the end of this section.

**Calls and time.** Without reruns the sitting makes 56 of the day's 500 calls: 4, 2, 4, 9, 3, 2, 20, 7 and
5 in steps 2 to 10. Other runs of the same UTC day count too. The pace adds at most 0.35 s per call, so
the 20 calls of step 8 fit easily in its 90 seconds. The minutes in the steps add up to 17.

**Casper has ready:** rusty-slack signed in, the official Slack app and a Terminal window open, at
least one starred conversation, no unsent draft in his self-DM, and an app message for step 10. Every
step uses the first workspace in the app's stored list. He has one, so that is the one. Step 2 checks
it.

**When a step fails**, unless the step says otherwise: note the error code and go on with the next
step. `rate_limited_until` or `ratelimited`: wait a minute and rerun. `daily_budget_spent`: stop, and
go on after 00:00 UTC. Never rebuild during the sitting.

**A second Keychain prompt.** One is expected, at the first `auth.test` of step 2 (or its rerun, when
nobody answered or he denied it by mistake). At any later one Casper clicks **Deny** and says so. The agent runs nothing else on the session. It asks which button he clicked
at the first prompt, runs `scripts/sign-live-tool --check "$live"` and compares the `cdhash:` line with the
one noted in step 2.

- He clicked **Allow**, the check passes and the cdhash is the same: not a swap. Allow covers one read
  only, so the next run had to ask again. Run `"$live" call auth.test` again, he clicks **Always Allow**,
  and once more: no prompt. Then go on. This second try happens once.
- The check fails or the cdhash differs: this is not the binary that was installed. Stop, whatever he
  clicked, and give him both hashes.
- The cdhash is the same but he clicked **Always Allow**, is not sure, or the second try prompts again:
  unexplained. Stop, and tell him so.

1. **Remove the old approvals (Casper, 1 min).** About 30 seconds of clicks.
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
   - Neither is there: nothing to remove. He cannot find the item, or macOS refuses: the agent
     notes that older builds may still be approved, and goes on.
2. **Install and Keychain (agent, 2 min).** Casper sits at the Mac before this starts.

   ```sh
   PATH="$HOME/.cargo/bin:$PATH" scripts/install-live-tool
   ```

   - Expect: `installed: ...` and `cdhash: ...`, the same cdhash as noted before he sat down. Another
     one: stop, before anything reads the session.
   - `unchanged: ...` means this build was installed before. If step 1 did not remove its approval,
     there is no prompt.
   - `not installed: ...` or a build error: the old tool is still in place. Stop, the sitting is off.
   - Then `"$live" methods` must list `stars.list` and `press`. If not, stop.

   ```sh
   "$live" call auth.test
   ```

   - Casper: a Keychain prompt names `slack-live`. He types his login password and clicks **Always
     Allow**, not Allow.
   - Expect: `"ok": true`. Run it once more: `"ok": true` again, without a prompt.
     If it prompts: "A second Keychain prompt", above.
   - The right workspace: `team` is `str(<n>)`, and `n` must be the number of characters in the name
     of Casper's workspace. If it differs, stop.
   - `backstop_timeout`: nobody answered within 170 seconds. Rerun. `keychain_read_failed`: he
     denied the first prompt. Rerun if that was a mistake, else stop.
3. **stars.list (agent, 1 min).** `"$live" call stars.list '{"page": 1, "count": 100}'`
   - Expect: `items[]` with `type` and `channel`, and `paging`.
4. **The picture check (agent, 1 min).** `"$live" edge-pictures a`, once, for the letter `a` only.
   - Expect: counts only. Note them. What they mean: "The picture check".
5. **Schedule, move and delete a draft (#70, agent, 2 min).**

   ```sh
   at=$(( $(date +%s) + 86400 ))
   "$live" run '[
     {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}},
     {"self": "drafts.list"},
     {"self": "drafts.update", "params": {"draft_id": "$0/draft/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$(( at + 3600 ))'}},
     {"self": "drafts.delete", "params": {"draft_id": "$0/draft/id"}},
     {"self": "drafts.list"}]'
   ```

   - Expect: one draft in the first list, none in the last.
   - Step 0 fails with `attached_draft_exists`: the self-DM already has a draft. Run the delete block
     below, then rerun. If its list shows no `drafts`, the draft is Casper's own: he clears it.
   - Step 0 fails with `http_error`, `http_status_N`, `stalled`, `reply_not_json` or
     `backstop_timeout`: the draft may have been created. Run the delete block below, once per draft in
     its list, and skip step 6. If its list shows no `drafts`, nothing is left.
   - Step 0 fails with another error: nothing is scheduled. Skip step 6.
   - `draft_has_conflict`: the draft is still scheduled. Run this, which takes the id from the list:

     ```sh
     at=$(( $(date +%s) + 90000 ))
     "$live" run '[
       {"self": "drafts.list"},
       {"self": "drafts.update", "params": {"draft_id": "$0/drafts/0/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$at', "client_last_updated_ts": "now"}},
       {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id", "client_last_updated_ts": "now"}},
       {"self": "drafts.list"}]'
     ```

   - Any other error after step 0: the draft may still be scheduled. Run the delete block, once per
     draft in its list:

     ```sh
     "$live" run '[
       {"self": "drafts.list"},
       {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id"}}]'
     ```

   - Casper, before step 6: Drafts & sent in Slack shows no `[rusty-slack test]` item. If it does, he
     deletes it there, else it is sent to his self-DM a day later.
6. **Schedule one that arrives (#70, agent, 1 min).** It is due in 5 minutes, around the end of step 8.

   ```sh
   at=$(( $(date +%s) + 300 ))
   date -r $at +%H:%M:%S
   "$live" run '[
     {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}}]'
   ```

   - Expect: `"ok": true`. The agent tells Casper the printed time, gives him the block of step 7 and
     ends its turn.
   - `http_error`, `http_status_N`, `stalled`, `reply_not_json` or `backstop_timeout`: it may have been
     created. Run the delete block of step 5, once per draft in its list, and skip step 9.
   - Another error: nothing is scheduled. Skip step 9.
   - Casper: looks whether it shows under Scheduled in Drafts & sent, and says so. He leaves it alone.
7. **Star events (#29, #77, Casper, 2 min).** The tool cannot star, so he does it during a recording.

   ```sh
   "$HOME/Library/Application Support/rusty-slack/bin/slack-live" gateway --seconds 60 > /tmp/slack-live-stars.json
   ```

   - Casper: pastes that in Terminal, waits 10 seconds, stars one conversation in Slack, waits a few
     seconds, and unstars it. After a minute the shell prompt is back: he tells the agent.
   - Expect, in the file: `star_added` and `star_removed` in `counts`, and where the channel sits in
     `events`. `"ok": true` with neither: the gateway does not send them. Note that on #77.
   - `connect_failed` or `connect_timeout`: once more.
8. **Saved events and own writes (#29, #72, agent, 2 min).** Casper: nothing, unless a delete fails.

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
     `"$live" self conversations.history '{"channel": "self", "limit": 3}'`, then remove it. If
     `saved.add` had worked and `saved.delete` had not, run the first line too:

     ```sh
     "$live" self saved.delete '{"item_type": "message", "item_id": "self", "ts": "<ts>"}'
     "$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
     ```

     Rerun once without the failed step.
   - `chat.delete` itself fails: Casper deletes the `[rusty-slack test]` message in his self-DM in
     Slack. No rerun.
9. **Did it arrive (#70, agent, 1 min).** Not before the time from step 6: if it is early, the agent
   ends its turn and Casper says when it is past.

   ```sh
   "$live" self conversations.history '{"channel": "self", "limit": 3}'
   ```

   - Expect: a message `[rusty-slack test] scheduled`. Delete it with its `ts`, as in step 8.
     If `chat.delete` fails, Casper deletes it in Slack.
   - Not there two minutes after the time: note that, and run the delete block of step 5.
10. **The one press (Casper, 4 min).** Last, because it can change something outside Slack. He picks an
    app message with a button that is harmless to press, and copies its link.
    `.../archives/C0123ABCD/p1700000001000100` is channel `C0123ABCD` and ts `1700000001.000100`: a dot
    before the last six digits, and nothing from a `?` on. `button` counts from 1.
    - Casper, in Terminal, with his own target filled in. It starts a recording, waits 10 seconds for it
      to connect, then asks for the press:

      ```sh
      live="$HOME/Library/Application Support/rusty-slack/bin/slack-live"
      "$live" gateway --seconds 120 > /tmp/slack-live-press-events.json &
      sleep 10
      "$live" press '{"channel": "C0123ABCD", "ts": "1700000001.000100", "button": 1}' | tee /tmp/slack-live-press.json
      wait
      ```

    - The dialog comes up a few seconds later and stays for 60 seconds. He compares the button's number
      and style with the message in Slack, then approves with Touch ID or cancels. About two minutes
      after the start the shell prompt is back: he tells the agent, and says what changed in Slack.
    - Expect: `"ok": true` in the press file, then `message/message_changed` or a `view_*` event in the
      events file.
    - `"refused"`: nothing was sent. If he cancelled, or the message does not fit (its buttons sit in an
      attachment, for example), he may run it again with another message or skip it.
    - `"error"`: it may have landed. Do not press again. Note the code and what he sees in Slack.
      Another try is his decision.

**After it (agent).** Record in docs/reference/drafts-and-actions.md what each step showed, with the
date, note the outcome on #29, #70, #72 and #77, tell Casper which rows of the table in "The picture check"
the counts of step 4 match, and delete the three files:
`rm -f /tmp/slack-live-stars.json /tmp/slack-live-press-events.json /tmp/slack-live-press.json`

Not in this rebuild, still open on #72: `client_msg_id` on `chat.postMessage`, the raw upload
methods, `files.share` and deleting files.
